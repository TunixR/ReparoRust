use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use app::testing::use_model;
use laravel::db;
use laravel::prelude::*;
use laravel::task;
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use tokio::join;

use crate::provider::Provider;
use crate::support;

#[laravel::test]
async fn a_met_condition_leads_to_its_step_and_outlives_the_graph_in_the_trace(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph_of(
        "Say what went wrong.",
        json!({}),
        Some(support::failure_report()),
    )
    .await;
    support::add_step("explain", json!({}), json!({}), None).await;
    support::add_transition("infer", "explain", 2, None).await;
    lead_ui_failures_to_repair().await;
    let turns = [report_of("ui"), vec![MockTurn::text("Repaired.")]];
    use_model(&app, MockModel::from_turns(turns.concat()));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    db::query!("DELETE FROM graphs").statement().await?;
    let only_ui = json!({"field": "failure", "op": "eq", "value": "ui"});
    assert_eq!(
        steps().await?,
        json!([
            {"position": 0, "step": "infer", "status": "completed", "error": null, "condition": null},
            {"position": 1, "step": "repair", "status": "completed", "error": null, "condition": only_ui.clone()}
        ])
    );
    let copy = db::query!(
        "SELECT jsonb_path_query_first(configuration, '$.steps[*].transitions[0].condition') \
         FROM graph_runs"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(copy, Some(only_ui));
    Ok(())
}

#[laravel::test]
async fn a_condition_that_is_not_met_leaves_the_choice_to_the_next_transition(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_that_repairs_only_ui_failures().await;
    support::add_step("explain", json!({}), json!({}), None).await;
    support::add_transition("infer", "explain", 2, None).await;
    let turns = [
        report_of("network"),
        vec![MockTurn::text("It's the network.")],
    ];
    use_model(&app, MockModel::from_turns(turns.concat()));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(names(&steps().await?), ["infer", "explain"]);
    Ok(())
}

#[laravel::test]
async fn a_recovery_ends_after_a_step_that_no_transition_continues(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_that_repairs_only_ui_failures().await;
    use_model(&app, MockModel::from_turns(report_of("network")));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(ending.message["content"]["success"], false);
    let expected = json!([{
        "status": "completed", "last_step": "infer", "steps": 1,
        "reason": "No agent named a Task to continue from"
    }]);
    assert_eq!(graph_runs().await?, expected);
    Ok(())
}

#[laravel::test]
async fn a_recovery_that_takes_all_its_steps_ends_as_failed(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_that_goes_round().await;
    use_model(&app, MockModel::from_turns(["1", "2", "1", "2", "3"]));
    let backend = support::serve(&app).await;

    let payload = support::payload();
    let unset = backend.open(&key).await.hand_over(&payload).await;
    db::query!("UPDATE graphs SET max_steps = 3")
        .statement()
        .await?;
    let set = backend.open(&key).await.hand_over(&payload).await;

    for ending in [unset, set] {
        assert_eq!(ending.message["type"], "done", "{}", ending.message);
        assert_eq!(ending.message["content"]["success"], false);
    }
    let expected = json!([
        {
            "status": "failed", "last_step": "repair", "steps": 2,
            "reason": "The Recovery reached its graph's limit of steps: 2"
        },
        {
            "status": "failed", "last_step": "infer", "steps": 3,
            "reason": "The Recovery reached its graph's limit of steps: 3"
        }
    ]);
    assert_eq!(graph_runs().await?, expected);
    Ok(())
}

#[laravel::test]
async fn a_recovery_past_its_deadline_ends_as_failed_during_its_step(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_that_goes_round().await;
    db::query!("UPDATE graphs SET run_timeout_seconds = 0.5, step_timeout_seconds = 10")
        .statement()
        .await?;
    let mut provider = Provider::serve_every_model().await;
    let backend = support::serve(&app).await;
    let robot = backend.open(&key).await;
    let payload = support::payload();
    let only_the_first_answered = async {
        let (_, answer) = provider.request().await;
        answer.text("The Pay button is gone.");
        provider.request().await
    };

    let (ending, _unanswered) = join!(robot.hand_over(&payload), only_the_first_answered);

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(ending.message["content"]["success"], false);
    let reason = "The Recovery ran past its graph's deadline of 0.5 seconds";
    let expected =
        json!([{"status": "failed", "last_step": "repair", "steps": 2, "reason": reason}]);
    assert_eq!(graph_runs().await?, expected);
    let steps = steps().await?;
    assert_eq!(steps[1]["status"], "failed");
    assert_eq!(steps[1]["error"], reason);
    Ok(())
}

#[laravel::test]
async fn a_step_past_its_deadline_is_stopped_and_ends_the_recovery_as_failed(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_that_goes_round().await;
    db::query!("UPDATE graphs SET step_timeout_seconds = 0.5")
        .statement()
        .await?;
    let mut provider = Provider::serve_every_model().await;
    let backend = support::serve(&app).await;
    let robot = backend.open(&key).await;
    let payload = support::payload();

    let (ending, _unanswered) = join!(robot.hand_over(&payload), provider.request());

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    let reason = "The step ran past its deadline of 0.5 seconds";
    let expected =
        json!([{"status": "failed", "last_step": "infer", "steps": 1, "reason": reason}]);
    assert_eq!(graph_runs().await?, expected);
    assert_eq!(steps().await?[0]["error"], reason);
    let ended = db::query!("SELECT ended_at IS NOT NULL FROM agent_runs")
        .scalar::<bool>()
        .await?;
    assert_eq!(ended, Some(true));
    Ok(())
}

#[laravel::test]
async fn an_agent_disabled_during_a_recovery_ends_it_before_the_next_step(
    app: Application,
) -> laravel::Result<()> {
    let ended = disable_during_a_recovery(&app, "repair agent").await?;

    assert_eq!(ended, stopped_before_repair("repair agent"));
    Ok(())
}

#[laravel::test]
async fn an_agent_of_a_later_step_disabled_during_a_recovery_ends_it_too(
    app: Application,
) -> laravel::Result<()> {
    let ended = disable_during_a_recovery(&app, "check agent").await?;

    assert_eq!(ended, stopped_before_repair("check agent"));
    Ok(())
}

#[laravel::test]
async fn an_agent_that_others_call_disabled_during_a_recovery_ends_it_too(
    app: Application,
) -> laravel::Result<()> {
    let ended = disable_during_a_recovery(&app, "Invoice reader").await?;

    assert_eq!(ended, stopped_before_repair("Invoice reader"));
    Ok(())
}

async fn disable_during_a_recovery(app: &Application, agent: &str) -> laravel::Result<Value> {
    let key = support::add_robot_key(app, "invoices").await;
    make_graph_that_goes_round().await;
    support::add_step("check", json!({}), json!({}), None).await;
    support::add_called_agent("Invoice reader", json!({}), None, 1).await;
    let mut provider = Provider::serve_every_model().await;
    let backend = support::serve(app).await;
    let robot = backend.open(&key).await;
    let payload = support::payload();
    let replaced_and_disabled = async move {
        let (_, answer) = provider.request().await;
        db::query!(
            "UPDATE steps SET agent_id = (SELECT id FROM agents WHERE name = 'Recovery Inferer')"
        )
        .statement()
        .await?;
        db::query!("UPDATE agents SET enabled = false WHERE name = {agent}")
            .statement()
            .await?;
        answer.text("The Pay button is gone.");
        task::spawn(async move {
            loop {
                provider.request().await.1.text("It went on.");
            }
        });
        Ok::<_, laravel::Error>(())
    };
    let (ending, disabled) = join!(robot.hand_over(&payload), replaced_and_disabled);
    disabled?;
    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    graph_runs().await
}

fn stopped_before_repair(agent: &str) -> Value {
    json!([{
        "status": "failed", "last_step": "infer", "steps": 1,
        "reason": format!("The agent `{agent}` was disabled, so the Recovery stopped before `repair`")
    }])
}

#[laravel::test]
async fn a_condition_that_cant_be_evaluated_isnt_met_and_is_logged(
    app: Application,
) -> laravel::Result<()> {
    let logs = Arc::new(Logs::default());
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(Arc::clone(&logs))
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let key = support::add_robot_key(&app, "invoices").await;
    let outputs = Some(support::failure_report());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), outputs).await;
    support::add_step("repair", json!({}), json!({}), None).await;
    support::add_step("explain", json!({}), json!({}), None).await;
    let on_no_output = json!({"not": {"field": "cause", "op": "eq", "value": "ui"}});
    support::add_transition("infer", "repair", 1, Some(on_no_output)).await;
    support::add_transition("infer", "explain", 2, None).await;
    let turns = [report_of("ui"), vec![MockTurn::text("Explained.")]];
    use_model(&app, MockModel::from_turns(turns.concat()));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(names(&steps().await?), ["infer", "explain"]);
    let transition = db::query!("SELECT id::text FROM transitions WHERE priority = 1")
        .scalar::<String>()
        .await?
        .expect("the transition");
    let logs = String::from_utf8(logs.0.lock().unwrap().clone()).expect("text");
    let warning = logs
        .lines()
        .find(|line| line.contains(&transition))
        .unwrap_or_else(|| panic!("no log names the transition:\n{logs}"));
    assert!(warning.contains("WARN"), "{warning}");
    assert!(warning.contains("no output has `cause`"), "{warning}");
    Ok(())
}

#[laravel::test]
async fn a_step_gets_its_inputs_from_its_map_the_recovery_and_the_latest_outputs(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    let outputs = Some(failure_and_os());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), outputs.clone()).await;
    support::add_step("look", json!({}), json!({}), outputs).await;
    let text = json!({"type": "string"});
    let inputs = json!({
        "os": text, "failure": text, "first": text, "code": text, "tries": {"default": 3},
        "previous_state": {"type": ["string", "null"]}
    });
    let input_map = json!({
        "first": "infer.failure",
        "code": "recovery.errored_act.error_code",
        "previous_state": "recovery.errored_act.input"
    });
    support::add_step("repair", inputs, input_map, None).await;
    support::add_transition("infer", "look", 1, None).await;
    support::add_transition("look", "repair", 1, None).await;
    let turns = [
        MockTurn::text("I know what went wrong."),
        support::report(json!({"failure": "Pay is gone", "os": "Windows"})),
        MockTurn::text("I looked again."),
        support::report(json!({"failure": "Pay moved", "os": "Windows"})),
        MockTurn::text("Repaired."),
    ];
    use_model(&app, MockModel::from_turns(turns));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let bound = db::query!(
        "SELECT ar.inputs FROM agent_runs ar JOIN step_runs sr ON sr.id = ar.step_run_id \
         WHERE sr.step_name = 'repair'"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(
        bound,
        Some(json!({
            "os": "Linux", "failure": "Pay moved", "first": "Pay is gone",
            "code": "ELEMENT_NOT_FOUND", "tries": 3, "previous_state": null
        }))
    );
    Ok(())
}

#[laravel::test]
async fn a_map_to_a_step_that_ran_twice_gives_its_latest_outputs(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    let outputs = Some(support::failure_report());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), outputs).await;
    let inputs = json!({"task": {"type": "string"}});
    let input_map = json!({"task": "infer.failure"});
    support::add_step("repair", inputs, input_map, None).await;
    support::add_transition("infer", "repair", 1, None).await;
    support::add_transition("repair", "infer", 1, None).await;
    db::query!("UPDATE graphs SET max_steps = 4")
        .statement()
        .await?;
    let repaired = || vec![MockTurn::text("Repaired.")];
    let turns = [
        report_of("first"),
        repaired(),
        report_of("second"),
        repaired(),
    ];
    use_model(&app, MockModel::from_turns(turns.concat()));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let tasks = db::query!(
        "SELECT jsonb_agg(ar.inputs->'task' ORDER BY sr.position) FROM agent_runs ar \
         JOIN step_runs sr ON sr.id = ar.step_run_id WHERE sr.step_name = 'repair'"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(tasks, Some(json!(["first", "second"])));
    Ok(())
}

#[laravel::test]
async fn a_step_without_one_of_its_inputs_fails_the_recovery(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    let inputs = json!({"failure": {"type": "string"}});
    support::add_step("repair", inputs, json!({}), None).await;
    support::add_transition("infer", "repair", 1, None).await;
    use_model(&app, MockModel::from_turns(["The Pay button is gone."]));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    let steps = steps().await?;
    assert_eq!(steps[1]["status"], "failed");
    let error = "The step `repair` has wrong inputs: \"failure\" is a required property";
    assert_eq!(steps[1]["error"], error);
    Ok(())
}

#[derive(Default)]
struct Logs(Mutex<Vec<u8>>);

impl Write for &Logs {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(line)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn failure_and_os() -> Value {
    json!({
        "type": "object",
        "description": "What went wrong",
        "properties": {"failure": {"type": "string"}, "os": {"type": "string"}},
        "required": ["failure", "os"]
    })
}

async fn make_graph_that_repairs_only_ui_failures() {
    let outputs = Some(support::failure_report());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), outputs).await;
    lead_ui_failures_to_repair().await;
}

async fn lead_ui_failures_to_repair() {
    support::add_step("repair", json!({}), json!({}), None).await;
    let only_ui = json!({"field": "failure", "op": "eq", "value": "ui"});
    support::add_transition("infer", "repair", 1, Some(only_ui)).await;
}

async fn make_graph_that_goes_round() {
    support::make_recovery_graph().await;
    support::add_step("repair", json!({}), json!({}), None).await;
    support::add_transition("infer", "repair", 1, None).await;
    support::add_transition("repair", "infer", 1, None).await;
}

fn report_of(failure: &str) -> Vec<MockTurn> {
    vec![
        MockTurn::text("I know what went wrong."),
        support::report(json!({"failure": failure})),
    ]
}

fn names(steps: &Value) -> Vec<&str> {
    let steps = steps.as_array().expect("steps");
    steps
        .iter()
        .filter_map(|step| step["step"].as_str())
        .collect()
}

async fn graph_runs() -> laravel::Result<Value> {
    let runs = db::query!(
        "SELECT jsonb_agg(jsonb_build_object('status', status, 'last_step', last_step, \
         'reason', failure_reason, 'steps', \
         (SELECT count(*) FROM step_runs WHERE graph_run_id = graph_runs.id)) ORDER BY id) \
         FROM graph_runs WHERE ended_at IS NOT NULL"
    )
    .scalar::<Value>()
    .await?;
    Ok(runs.expect("graph runs that ended"))
}

async fn steps() -> laravel::Result<Value> {
    let steps = db::query!(
        "SELECT jsonb_agg(jsonb_build_object('position', position, 'step', step_name, \
         'status', status, 'error', error, 'condition', condition) ORDER BY position) \
         FROM step_runs"
    )
    .scalar::<Value>()
    .await?;
    Ok(steps.expect("steps that ran"))
}
