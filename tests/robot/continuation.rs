use app::testing::use_model;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use strands::types::{ContentBlock, ToolUseBlock};

use crate::support;

const APPROVALS: &str = r#"
<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL">
  <process id="approvals">
    <startEvent id="start"/>
    <task id="open_requests" name="Open the requests"/>
    <exclusiveGateway id="each_request" name="For each request"/>
    <task id="approve" name="Click Approve"/>
    <exclusiveGateway id="next_request"/>
    <endEvent id="end"/>
    <sequenceFlow id="f1" sourceRef="start" targetRef="open_requests"/>
    <sequenceFlow id="f2" sourceRef="open_requests" targetRef="each_request"/>
    <sequenceFlow id="f3" sourceRef="each_request" targetRef="approve"/>
    <sequenceFlow id="f4" sourceRef="approve" targetRef="next_request"/>
    <sequenceFlow id="f5" sourceRef="next_request" targetRef="each_request"/>
    <sequenceFlow id="f6" sourceRef="next_request" targetRef="end"/>
  </process>
</definitions>"#;

#[laravel::test]
async fn the_robot_continues_only_from_a_task_of_its_process_model(app: Application) {
    let model = MockModel::from_turns([
        continue_from("call-1", "aprove", &[2]),
        continue_from("call-2", "approve", &[2]),
        MockTurn::text("The Robot can go on."),
        support::report(json!({"success": true})),
    ]);

    let ending = recover(&app, &model).await;

    assert_eq!(ending.close_code, 1000);
    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(
        ending.message["content"],
        json!({
            "success": true,
            "process_finished": false,
            "continue_from_task_id": "approve",
            "loop_iteration": [2],
            "variables": {"invoice": "INV-7", "attempts": 2}
        })
    );
    let refusal = last_message(&model, 1);
    assert!(
        refusal.contains(
            "`aprove` is not a Task of the Process model; \
             valid Tasks: open_requests (Open the requests), approve (Click Approve)"
        ),
        "{refusal}"
    );
}

#[laravel::test]
async fn a_robot_whose_process_the_recovery_finished_has_nothing_left_to_run(app: Application) {
    let finished = json!({
        "recovered": true, "process_finished": true,
        "continue_from_task_id": "not_a_task", "loop_iteration": [-1]
    });
    let model = MockModel::from_turns([
        decide("call-1", finished),
        MockTurn::text("The Process is finished."),
        support::report(json!({"success": true})),
    ]);

    let ending = recover(&app, &model).await;

    assert_eq!(
        ending.message["content"],
        json!({
            "success": true,
            "process_finished": true,
            "continue_from_task_id": null,
            "loop_iteration": [],
            "variables": {"invoice": "INV-7", "attempts": 2}
        })
    );
}

#[laravel::test]
async fn only_a_reported_success_with_a_continuation_is_claimed_and_kept_as_the_answer(
    app: Application,
) -> laravel::Result<()> {
    let not_recovered = json!({
        "recovered": false, "process_finished": false,
        "continue_from_task_id": "not_a_task", "loop_iteration": [-1]
    });
    let named = || continue_from("call-1", "approve", &[2]);
    let runs = [
        (named(), true, None),
        (
            named(),
            false,
            Some("The last agent did not report success"),
        ),
        (
            decide("call-1", not_recovered),
            true,
            Some("An agent said that the run was not recovered"),
        ),
    ];
    let approvals = Approvals::set_up(&app).await;

    for (decision, success, reason) in runs {
        let model = MockModel::from_turns([
            decision,
            MockTurn::text("Decided."),
            support::report(json!({"success": success})),
        ]);
        let ending = approvals.recover(&model).await;

        let claimed = reason.is_none();
        let content = &ending.message["content"];
        assert_eq!(ending.message["type"], "done", "{}", ending.message);
        assert_eq!(content["success"], claimed, "{reason:?}");
        assert_eq!(
            content["continue_from_task_id"],
            json!(claimed.then_some("approve"))
        );
        let kept = db::query!(
            "SELECT jsonb_build_object('answer', answer, 'reason', failure_reason, \
                 'status', status, 'claimed', claimed_success) \
             FROM graph_runs JOIN recoveries ON recoveries.id = recovery_id \
             ORDER BY graph_runs.id DESC LIMIT 1"
        )
        .scalar::<Value>()
        .await?;
        let expected = json!({
            "answer": ending.message, "reason": reason, "status": "completed", "claimed": claimed
        });
        assert_eq!(kept, Some(expected));
    }
    Ok(())
}

#[laravel::test]
async fn a_call_over_the_limit_is_refused_and_the_agent_goes_on(
    app: Application,
) -> laravel::Result<()> {
    let model = MockModel::from_turns([
        MockTurn::content(
            [
                ("call-1", "approve", vec![2]),
                ("call-2", "open_requests", vec![]),
            ]
            .map(|(id, task_id, passes)| {
                ContentBlock::ToolUse(ToolUseBlock::new(
                    "set_continuation",
                    id,
                    continuation(task_id, &passes),
                ))
            })
            .to_vec(),
        ),
        MockTurn::text("The Robot can go on."),
        support::report(json!({"success": true})),
    ]);

    let ending = recover(&app, &model).await;

    assert_eq!(
        ending.message["content"]["continue_from_task_id"],
        "approve"
    );
    let calls = db::query!(
        "SELECT jsonb_agg(jsonb_build_object('tool', tool_calls.name, 'agent', agents.name, \
             'task', tool_calls.inputs -> 'continue_from_task_id', 'output', tool_calls.output, \
             'succeeded', succeeded, 'in_order', tool_calls.ended_at >= tool_calls.started_at) \
             ORDER BY tool_calls.started_at) \
         FROM tool_calls JOIN agent_runs ON agent_runs.id = agent_run_id \
         JOIN agents ON agents.id = agent_id"
    )
    .scalar::<Value>()
    .await?;
    let expected = json!([
        {
            "tool": "set_continuation", "agent": "Recovery Inferer", "task": "approve",
            "output": "The Robot continues from approve (Click Approve), in pass 2 of \
                       each_request (For each request).",
            "succeeded": true, "in_order": true
        },
        {
            "tool": "set_continuation", "agent": "Recovery Inferer", "task": "open_requests",
            "output": "`set_continuation` has reached its limit of calls in this run: 1. Go on without it",
            "succeeded": false, "in_order": true
        }
    ]);
    assert_eq!(calls, Some(expected));
    Ok(())
}

#[laravel::test]
async fn an_agent_is_sent_back_until_its_required_tool_has_worked(app: Application) {
    let model = MockModel::from_turns([
        MockTurn::text("The Robot can go on."),
        continue_from("call-1", "aprove", &[2]),
        MockTurn::text("I named the Task."),
        continue_from("call-2", "approve", &[2]),
        MockTurn::text("Now I did."),
        support::report(json!({"success": true})),
    ]);

    let ending = recover(&app, &model).await;

    assert_eq!(
        ending.message["content"]["continue_from_task_id"],
        "approve"
    );
    for sent_back in [1, 3] {
        let reminder = last_message(&model, sent_back);
        assert!(
            reminder.contains("not finished: `set_continuation` has not worked yet"),
            "{reminder}"
        );
    }
}

#[laravel::test]
async fn an_agent_that_ignores_three_reminders_goes_on_without_its_required_tool(app: Application) {
    let mut turns = vec![MockTurn::text("The Robot can go on."); 4];
    turns.push(support::report(json!({"success": true})));
    let model = MockModel::from_turns(turns);

    let ending = recover(&app, &model).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(ending.message["content"]["success"], false);
    assert_eq!(model.requests().len(), 5);
}

#[laravel::test]
async fn inputs_a_model_wrote_as_text_are_read_and_wrong_ones_are_refused(app: Application) {
    let model = MockModel::from_turns([
        decide(
            "call-1",
            json!({"recovered": "maybe", "process_finished": false, "loop_iteration": [2], "why": "it works"}),
        ),
        decide(
            "call-2",
            json!({
                "recovered": "true", "process_finished": "false",
                "continue_from_task_id": "approve", "loop_iteration": "[2]"
            }),
        ),
        MockTurn::text("The Robot can go on."),
        support::report(json!({"success": true})),
    ]);

    let ending = recover(&app, &model).await;

    let content = &ending.message["content"];
    assert_eq!(content["continue_from_task_id"], "approve", "{content}");
    assert_eq!(content["loop_iteration"], json!([2]));
    let refusal = last_message(&model, 1);
    for wrong in [
        "recovered: \\\"maybe\\\" is not of type",
        "'why' was unexpected",
    ] {
        assert!(refusal.contains(wrong), "{refusal}");
    }
}

#[laravel::test]
async fn a_null_task_id_counts_as_left_out(app: Application) {
    let not_recovered = json!({
        "recovered": false, "process_finished": false,
        "continue_from_task_id": null, "loop_iteration": []
    });
    let model = MockModel::from_turns([
        decide("call-1", not_recovered),
        MockTurn::text("The run is lost."),
        support::report(json!({"success": false})),
    ]);

    let ending = recover(&app, &model).await;

    assert_eq!(ending.message["content"]["success"], false);
    let offered = model.requests()[0].tool_specs[0].input_schema.clone();
    let offered = offered.expect("the tool's inputs");
    assert_eq!(
        offered["properties"]["continue_from_task_id"]["type"],
        "string"
    );
    for (name, rules) in offered["properties"].as_object().expect("inputs by name") {
        assert!(rules["description"].is_string(), "{name}: {rules}");
    }
    assert_eq!(
        offered["required"],
        json!(["recovered", "process_finished", "loop_iteration"])
    );
    let answer = last_message(&model, 1);
    assert!(
        answer.contains("The Robot is told that the run was not recovered."),
        "{answer}"
    );
}

#[laravel::test]
async fn the_trace_keeps_the_tools_an_agent_had_when_it_ran(
    app: Application,
) -> laravel::Result<()> {
    recover(&app, &names_a_task()).await;
    db::query!("DELETE FROM tool_grants").statement().await?;

    let kept = db::query!(
        "SELECT jsonb_path_query_array(configuration, '$.steps[*].agent.tool_grants[*]') \
         FROM graph_runs"
    )
    .scalar::<Value>()
    .await?
    .expect("the grants");

    let had = kept
        .as_array()
        .expect("the grants")
        .iter()
        .map(|grant| json!([grant["tool"]["name"], grant["max_calls"], grant["required"]]))
        .collect::<Vec<_>>();
    assert_eq!(had, [json!(["set_continuation", 1, true])]);
    Ok(())
}

#[laravel::test]
async fn a_message_is_dated_when_the_model_finished_it_not_when_its_tool_did(
    app: Application,
) -> laravel::Result<()> {
    recover(&app, &names_a_task()).await;

    let calls_the_tool = json!([{"toolUse": {"toolUseId": "call-1"}}]);
    let dated_first = db::query!(
        "SELECT messages.sent_at <= tool_calls.started_at FROM messages, tool_calls \
         WHERE messages.content @> {calls_the_tool}"
    )
    .scalar::<bool>()
    .await?;

    assert_eq!(dated_first, Some(true));
    Ok(())
}

#[laravel::test]
async fn a_tool_call_that_cant_be_kept_ends_the_recovery(app: Application) -> laravel::Result<()> {
    let approvals = Approvals::set_up(&app).await;
    db::query!("ALTER TABLE tool_calls ADD CHECK (output IS NULL)")
        .statement()
        .await?;
    let model = names_a_task();

    let ending = approvals.recover(&model).await;

    assert_eq!(
        ending.message["code"], "INTERNAL_ERROR",
        "{}",
        ending.message
    );
    assert_eq!(model.requests().len(), 1);
    Ok(())
}

struct Approvals {
    app: Application,
    backend: support::Backend,
    key: String,
}

impl Approvals {
    async fn set_up(app: &Application) -> Self {
        let outputs = json!({
            "type": "object",
            "properties": {"success": {"type": "boolean"}},
            "required": ["success"]
        });
        support::make_recovery_graph_of("Name the Task.", json!({}), Some(outputs)).await;
        let backend = support::serve(app).await;
        support::grant_tool("Recovery Inferer", "set_continuation", 1, true).await;
        Self {
            app: app.clone(),
            backend,
            key: support::add_robot_key(app, "invoices").await,
        }
    }

    async fn recover(&self, model: &MockModel) -> support::Ending {
        use_model(&self.app, model.clone());
        let mut payload = support::payload();
        payload["model"] = json!(APPROVALS);
        self.backend.open(&self.key).await.hand_over(&payload).await
    }
}

async fn recover(app: &Application, model: &MockModel) -> support::Ending {
    Approvals::set_up(app).await.recover(model).await
}

fn names_a_task() -> MockModel {
    MockModel::from_turns([
        continue_from("call-1", "approve", &[2]),
        MockTurn::text("The Robot can go on."),
        support::report(json!({"success": true})),
    ])
}

fn continue_from(id: &str, task_id: &str, passes: &[i64]) -> MockTurn {
    decide(id, continuation(task_id, passes))
}

fn continuation(task_id: &str, passes: &[i64]) -> Value {
    json!({
        "recovered": true, "process_finished": false,
        "continue_from_task_id": task_id, "loop_iteration": passes
    })
}

fn decide(id: &str, inputs: Value) -> MockTurn {
    support::call("set_continuation", id, inputs)
}

fn last_message(model: &MockModel, request: usize) -> String {
    let requests = model.requests();
    let message = requests[request].messages.last().expect("a message");
    serde_json::to_string(&message.content).expect("a message is JSON")
}
