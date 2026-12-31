use std::time::Duration;

use app::testing::use_model;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::ModelError;
use strands::models::streaming::Usage;
use strands::testing::{MockModel, MockTurn};

use crate::support::{self, Robot};
use crate::ui::{Ui, click, latest_report, refusal, screenshot};

fn invoice() -> Value {
    json!({
        "type": "object",
        "properties": {"invoice": {"type": "string", "description": "Which one"}},
        "required": ["invoice"]
    })
}

fn amount() -> Value {
    json!({
        "type": "object",
        "properties": {"text": {"type": "string"}},
        "required": ["text"]
    })
}

#[laravel::test]
async fn an_agent_calls_another_as_a_tool_and_the_trace_shows_its_run_under_the_callers(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    let outputs = Some(support::failure_report());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), outputs).await;
    support::add_called_agent("Invoice-Reader 2", invoice(), Some(amount()), 1).await;
    let model = MockModel::from_turns([
        support::call("invoice_reader_2", "read-1", json!({"invoice": "INV-7"})),
        MockTurn::text("It says 12.").with_usage(Usage::new(100, 10, 110)),
        support::report(json!({"text": "12"})).with_usage(Usage::new(200, 20, 220)),
        MockTurn::text("The amount is there."),
        support::report(json!({"failure": "Pay moved"})),
    ]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let requests = model.requests();
    let offered = &requests[0].tool_specs[0];
    assert_eq!(offered.name, "invoice_reader_2");
    assert_eq!(offered.description, "Does the work of Invoice-Reader 2");
    assert_eq!(offered.input_schema, Some(invoice()));
    assert_eq!(
        support::last_message(&model, 1),
        json!([{"text": "Work as Invoice-Reader 2.\ninvoice: INV-7"}])
    );
    assert_eq!(
        support::last_message(&model, 3)[0]["toolResult"],
        json!({
            "toolUseId": "read-1", "status": "success",
            "content": [{"json": {"text": "12"}}]
        })
    );
    let runs = db::query!(
        "SELECT jsonb_agg(jsonb_build_object( \
             'agent', agents.name, 'caller', callers.name, 'on_a_step', runs.step_run_id IS NOT NULL, \
             'inputs', runs.inputs, 'output', runs.output, 'input_tokens', runs.input_tokens, \
             'within_its_caller', runs.started_at >= parents.started_at \
                 AND runs.ended_at <= parents.ended_at, \
             'senders', (SELECT jsonb_agg(sender ORDER BY position) FROM messages \
                 WHERE agent_run_id = runs.id)) ORDER BY runs.started_at) \
         FROM agent_runs runs JOIN agents ON agents.id = runs.agent_id \
         JOIN recoveries ON recoveries.id = runs.recovery_id \
         LEFT JOIN agent_runs parents ON parents.id = runs.parent_run_id \
         LEFT JOIN agents callers ON callers.id = parents.agent_id"
    )
    .scalar::<Value>()
    .await?
    .expect("the runs");
    assert_eq!(runs[0]["agent"], "Recovery Inferer");
    assert_eq!(runs[0]["on_a_step"], true);
    let senders = ["backend", "model", "backend", "model", "backend"];
    assert_eq!(
        runs[1],
        json!({
            "agent": "Invoice-Reader 2", "caller": "Recovery Inferer", "on_a_step": false,
            "inputs": {"invoice": "INV-7"}, "output": {"text": "12"}, "input_tokens": 300,
            "within_its_caller": true, "senders": senders
        })
    );
    let tool_calls = db::query!("SELECT count(*) FROM tool_calls")
        .scalar::<i64>()
        .await?;
    assert_eq!(tool_calls, Some(0));
    Ok(())
}

#[laravel::test]
async fn a_call_to_an_agent_over_the_limit_is_refused_and_the_caller_goes_on(
    app: Application,
) -> laravel::Result<()> {
    let read = |id| support::call("invoice_reader", id, json!({"invoice": "INV-7"}));
    let runs = [
        (MockTurn::text("It says 12."), "success", "It says 12."),
        (
            MockTurn::error(|| ModelError::new("The provider is down").into()),
            "error",
            "Error: The provider is down",
        ),
    ];
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    support::add_called_agent("Invoice reader", invoice(), None, 1).await;
    let backend = support::serve(&app).await;

    for (first_run, status, told) in runs {
        let model = MockModel::from_turns([
            read("read-1"),
            first_run,
            read("read-2"),
            MockTurn::text("I go on without it."),
        ]);
        use_model(&app, model.clone());
        let robot = backend.open(&key).await;
        let ending = robot.hand_over(&support::payload()).await;

        assert_eq!(ending.message["type"], "done", "{}", ending.message);
        let first = support::last_message(&model, 2);
        assert_eq!(first[0]["toolResult"]["status"], status);
        assert_eq!(first[0]["toolResult"]["content"], json!([{"text": told}]));
        assert_eq!(
            refusal(&model, 3),
            "`invoice_reader` has reached its limit of calls in this run: 1. Go on without it"
        );
    }
    let called = db::query!("SELECT count(*) FROM agent_runs WHERE parent_run_id IS NOT NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(called, Some(2));
    Ok(())
}

#[laravel::test]
async fn a_nullable_input_is_offered_as_optional_and_reaches_the_called_agent_as_null_when_left_out(
    app: Application,
) -> laravel::Result<()> {
    let inputs = json!({
        "type": "object",
        "properties": {
            "amount": {"type": ["integer", "null"], "description": "In cents"},
            "due": {"anyOf": [{"type": "string", "format": "date"}, {"type": "null"}]},
            "way": {"enum": ["in", "null", null]},
            "currency": {"type": "string", "default": "EUR"},
            "lines": {"type": "array"}
        },
        "required": ["amount", "due", "currency", "lines"]
    });
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    support::add_called_agent("Invoice reader", inputs, None, 1).await;
    let model = MockModel::from_turns([
        support::call("invoice_reader", "read-1", json!({"amount": "12"})),
        support::call(
            "invoice_reader",
            "read-2",
            json!({"amount": "12", "currency": null, "lines": "[1, 2]"}),
        ),
        MockTurn::text("It says 12."),
        MockTurn::text("The amount is there."),
    ]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(
        model.requests()[0].tool_specs[0].input_schema,
        Some(json!({
            "type": "object",
            "properties": {
                "amount": {"type": "integer", "description": "In cents"},
                "due": {"type": "string", "format": "date"},
                "way": {"enum": ["in", "null"]},
                "currency": {"type": "string", "default": "EUR"},
                "lines": {"type": "array"}
            },
            "required": ["lines"]
        }))
    );
    assert_eq!(refusal(&model, 1), "\"lines\" is a required property");
    let given = db::query!("SELECT inputs FROM agent_runs WHERE parent_run_id IS NOT NULL")
        .scalar::<Value>()
        .await?;
    assert_eq!(
        given,
        Some(json!({
            "amount": 12, "due": null, "way": null, "currency": "EUR", "lines": [1, 2]
        }))
    );
    Ok(())
}

#[laravel::test]
async fn what_an_agent_reports_is_read_like_the_inputs_of_a_tool(
    app: Application,
) -> laravel::Result<()> {
    let outputs = json!({
        "type": "object",
        "properties": {"paid": {"type": "boolean"}, "amount": {"type": ["integer", "null"]}},
        "required": ["paid", "amount"]
    });
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph_of("Say what went wrong.", json!({}), Some(outputs)).await;
    let model = MockModel::from_turns([
        MockTurn::text("Pay moved."),
        support::report(json!({"paid": "false"})),
    ]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(
        model.requests()[1].tool_specs[0].input_schema,
        Some(json!({
            "type": "object",
            "properties": {"paid": {"type": "boolean"}, "amount": {"type": "integer"}},
            "required": ["paid"]
        }))
    );
    assert_eq!(
        latest_report().await?,
        json!({"paid": false, "amount": null})
    );
    Ok(())
}

#[laravel::test]
async fn a_called_agent_that_acts_on_the_ui_also_returns_its_messages_and_the_variables(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    let task = json!({
        "type": "object",
        "properties": {"task": {"type": "string"}},
        "required": ["task"]
    });
    support::add_called_agent("Clicker", task, None, 1).await;
    db::query!(
        "WITH agent AS (UPDATE agents SET type = 'acts_on_ui' WHERE name = 'Clicker') \
         UPDATE models SET coordinate_space = 'normalized_1000'"
    )
    .statement()
    .await?;
    let altered = json!({"name": "attempts", "value": 3});
    let model = MockModel::from_turns([
        support::call("clicker", "clicker-1", json!({"task": "Press Pay"})),
        click("click-1", 500, 500),
        support::call("alter_variable", "alter-1", altered.clone()),
        support::finish(true, "Pressed Pay."),
        MockTurn::text("Pay was pressed."),
    ]);
    use_model(&app, model.clone());
    let mut robot = support::serve(&app).await.open(&key).await;
    robot.start(&support::payload()).await;

    robot.show(Some("a form"), screenshot()).await;
    robot.perform(None).await;
    robot.show(Some("a receipt"), None).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let report = json!({
        "goal_reached": true, "summary": "Pressed Pay.",
        "actions": [{"name": "click", "worked": true}]
    });
    let called = |name: &str, id: &str, input: Value| json!([{"toolUse": {"name": name, "toolUseId": id, "input": input}}]);
    let mut told = report.clone();
    told["messages"] = json!([
        called("click", "click-1", json!({"point": {"x": 500, "y": 500}})),
        called("alter_variable", "alter-1", altered),
        called(
            "finished",
            "finished-1",
            json!({"goal_reached": true, "summary": "Pressed Pay."})
        ),
    ]);
    told["variables"] = json!({"invoice": "INV-7", "attempts": 3});
    assert_eq!(
        support::last_message(&model, 4)[0]["toolResult"]["content"],
        json!([{"json": told}])
    );
    assert_eq!(latest_report().await?, report);
    Ok(())
}

#[laravel::test]
async fn a_called_agent_calls_others_and_all_are_kept_in_what_the_recovery_ran_with(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    support::add_called_agent("Reader", json!({"type": "object"}), None, 1).await;
    support::add_called_agent("Checker", json!({"type": "object"}), None, 1).await;
    support::grant_agent("Reader", "Checker", 2).await;
    support::grant_agent("Checker", "Reader", 3).await;
    let model = MockModel::from_turns([
        support::call("reader", "read-1", json!({})),
        support::call("checker", "check-1", json!({})),
        MockTurn::text("It is right."),
        MockTurn::text("It says 12."),
        MockTurn::text("The amount is there."),
    ]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let callers = db::query!(
        "SELECT jsonb_object_agg(agents.name, callers.name) FROM agent_runs runs \
         JOIN agents ON agents.id = runs.agent_id \
         LEFT JOIN agent_runs parents ON parents.id = runs.parent_run_id \
         LEFT JOIN agents callers ON callers.id = parents.agent_id"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(
        callers,
        Some(json!({"Recovery Inferer": null, "Reader": "Recovery Inferer", "Checker": "Reader"}))
    );
    let kept = db::query!(
        "SELECT jsonb_object_agg(called->>'name', jsonb_build_array(called->>'prompt', \
             called->'model'->>'name', called->'agent_grants'->0->'max_calls')) \
         FROM graph_runs, jsonb_array_elements(configuration->'called_agents') called"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(
        kept,
        Some(json!({
            "Reader": ["Work as Reader.", "small-text", 2],
            "Checker": ["Work as Checker.", "small-text", 3]
        }))
    );
    Ok(())
}

async fn robot_while_a_called_agent_reports(
    app: &Application,
    step_timeout_seconds: Option<f64>,
) -> laravel::Result<Robot> {
    let key = support::add_robot_key(app, "invoices").await;
    support::make_recovery_graph().await;
    support::add_called_agent("Invoice reader", invoice(), Some(amount()), 1).await;
    db::query!("UPDATE models SET input_price = 3, output_price = 15")
        .statement()
        .await?;
    db::query!("UPDATE graphs SET step_timeout_seconds = {step_timeout_seconds}")
        .statement()
        .await?;
    let model = MockModel::from_turns([
        support::call("invoice_reader", "read-1", json!({"invoice": "INV-7"}))
            .with_usage(Usage::new(1_000, 0, 1_000)),
        MockTurn::text("It says 12.").with_usage(Usage::new(2_000, 0, 2_000)),
        support::report(json!({"text": "12"})).with_delay(Duration::from_secs(60)),
        MockTurn::text("Never asked for."),
    ]);
    use_model(app, model.clone());
    let mut robot = support::serve(app).await.open(&key).await;
    robot.start(&support::payload()).await;
    support::until_requested(&model, 3).await;
    Ok(robot)
}

async fn assert_both_runs_closed_with_their_cost() -> laravel::Result<()> {
    let runs = db::query!(
        "SELECT jsonb_agg(jsonb_build_array(runs.input_tokens, trim_scale(runs.cost), \
             runs.output, runs.ended_at <= coalesce(parents.ended_at, steps.ended_at)) \
             ORDER BY runs.started_at) \
         FROM agent_runs runs LEFT JOIN agent_runs parents ON parents.id = runs.parent_run_id \
         LEFT JOIN step_runs steps ON steps.id = runs.step_run_id"
    )
    .scalar::<Value>()
    .await?;
    let expected = json!([[1_000, 0.003, null, true], [2_000, 0.006, null, true]]);
    assert_eq!(runs, Some(expected));
    Ok(())
}

#[laravel::test]
async fn an_abort_ends_a_called_agent_and_its_caller_with_what_each_cost(
    app: Application,
) -> laravel::Result<()> {
    let mut robot = robot_while_a_called_agent_reports(&app, None).await?;

    robot
        .abort(json!({"error_code": "EnvironmentFailure"}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    assert_both_runs_closed_with_their_cost().await
}

#[laravel::test]
async fn the_deadline_of_a_step_ends_a_called_agent_and_its_caller_with_what_each_cost(
    app: Application,
) -> laravel::Result<()> {
    let robot = robot_while_a_called_agent_reports(&app, Some(1.0)).await?;

    let ending = robot.ending().await;

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    assert_both_runs_closed_with_their_cost().await
}

#[laravel::test]
async fn a_called_agent_that_says_nothing_still_answers_its_caller(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    support::add_called_agent("Reader", json!({"type": "object"}), None, 1).await;
    let model = MockModel::from_turns([
        support::call("reader", "read-1", json!({})),
        MockTurn::text(""),
        MockTurn::text("I go on."),
    ]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(
        support::last_message(&model, 2)[0]["toolResult"]["content"],
        json!([{"text": "The agent ended without saying anything."}])
    );
}

#[laravel::test]
async fn a_called_agent_that_reparo_cant_run_ends_the_recovery(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    support::add_called_agent("Clicker", json!({"type": "object"}), None, 1).await;
    db::query!("UPDATE agents SET type = 'acts_on_ui' WHERE name = 'Clicker'")
        .statement()
        .await?;
    let model = MockModel::from_turns([
        support::call("clicker", "clicker-1", json!({})),
        MockTurn::text("Never asked for."),
    ]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    assert_eq!(model.requests().len(), 1);
    let kept = db::query!(
        "SELECT jsonb_build_array(failure_reason, \
             (SELECT count(*) FROM agent_runs WHERE ended_at IS NOT NULL)) FROM graph_runs"
    )
    .scalar::<Value>()
    .await?;
    let reason = "The agent `Clicker` acts on the UI, and its Model `small-text` has no \
                  coordinate space";
    assert_eq!(kept, Some(json!([reason, 2])));
    Ok(())
}

#[laravel::test]
async fn what_an_agent_that_acts_on_the_ui_was_granted_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    support::add_called_agent("Reader", json!({"type": "object"}), None, 1).await;
    support::grant_tool("Recovery Inferer", "set_continuation", 1, false).await;
    db::query!("UPDATE tools SET gone_at = now()")
        .statement()
        .await?;
    db::query!("UPDATE agents SET enabled = false WHERE name = 'Reader'")
        .statement()
        .await?;
    let model = MockModel::from_turns([support::finish(true, "Repaired.")]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), None).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    Ok(())
}
