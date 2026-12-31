use std::net::TcpListener;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use tokio_tungstenite::tungstenite::Message;

use crate::acting::actions_on_record;
use crate::provider::Provider;
use crate::screenshots::screenshots_in_messages;
use crate::support;
use crate::ui::{Ui, click, screenshot};

#[laravel::test]
async fn an_abort_stops_the_model_call_in_flight_and_is_recorded_with_its_reason(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut provider = Provider::serve_every_model().await;
    let mut robot = ui.hand_over_payload(&support::payload()).await;
    robot.show(None, screenshot()).await;
    let (_, answer) = provider.request().await;

    robot
        .abort(json!({
            "error_code": "RecoveryDeadlineExceeded",
            "error_description": "The Recovery took longer than 300 seconds"
        }))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    answer.no_longer_awaited().await;
    let reason = "RecoveryDeadlineExceeded: The Recovery took longer than 300 seconds";
    let told = format!("The Robot ended the Recovery: {reason}");
    assert_eq!(
        on_record().await?,
        json!({
            "ended_by_robot": reason,
            "claimed_success": false,
            "failure_reason": told,
            "answer": null,
            "step_error": told,
            "statuses": ["failed", "failed"],
            "output": null,
            "ended": true,
            "senders": ["backend"]
        })
    );
    Ok(())
}

#[laravel::test]
async fn an_abort_stops_the_call_for_an_agents_report_too(app: Application) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    let report = Some(support::failure_report());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), report).await;
    let backend = support::serve(&app).await;
    let mut provider = Provider::serve_every_model().await;
    let mut robot = backend.open(&key).await;
    robot
        .send(Message::text(support::payload().to_string()))
        .await;
    provider.request().await.1.text("The Pay button is gone.");
    let (_, reporting) = provider.request().await;

    robot
        .abort(json!({"error_code": "RecoverySilenceTimeout"}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    reporting.no_longer_awaited().await;
    assert_eq!(
        on_record().await?["ended_by_robot"],
        "RecoverySilenceTimeout"
    );
    Ok(())
}

#[laravel::test]
async fn disabling_the_robot_key_changes_nothing_for_a_recovery_that_runs(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 500, 500), support::finish(true, "Done.")]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(None, screenshot()).await;
    let action = robot.receive().await;

    db::query!("UPDATE robot_keys SET enabled = false")
        .statement()
        .await?;

    robot.answer(&action, None).await;
    robot.show(Some("a menu"), None).await;
    assert_eq!(robot.ending().await.message["type"], "done");
    Ok(())
}

#[laravel::test]
async fn an_abort_during_an_action_is_not_its_answer_and_leaves_the_action_unknown(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 500, 500)]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(Some("a form"), screenshot()).await;
    robot.receive().await;

    robot
        .abort(json!({"error_code": "EnvironmentFailure", "error_description": null}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    assert_unknown(&actions_on_record().await?);
    assert_eq!(on_record().await?["ended_by_robot"], "EnvironmentFailure");
    assert_eq!(model.requests().len(), 1);
    Ok(())
}

#[laravel::test]
async fn a_connection_lost_during_an_action_leaves_the_action_unknown(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 500, 500)]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(Some("a form"), screenshot()).await;
    robot.receive().await;

    drop(robot);

    assert_eq!(
        once_ended().await?["failure_reason"],
        "The connection to the Robot was lost"
    );
    assert_unknown(&actions_on_record().await?);
    assert_eq!(model.requests().len(), 1);
    Ok(())
}

fn assert_unknown(actions: &Value) {
    assert_eq!(
        *actions,
        json!([{
            "name": "click", "worked": null, "observation_text": "a form", "ended": false,
            "model_inputs": {"point": {"x": 500, "y": 500}},
            "robot_inputs": {"point": {"x": 640, "y": 360}}
        }])
    );
}

#[laravel::test]
async fn an_abort_ends_an_agents_wait_at_once(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([support::call("wait", "wait-1", json!({"seconds": 30}))]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(None, screenshot()).await;
    support::soon(async {
        while db::query!("SELECT id FROM tool_calls WHERE name = 'wait'")
            .scalar::<laravel::str::Uuid>()
            .await?
            .is_none()
        {
            laravel::task::sleep(Duration::from_millis(5)).await;
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;

    let aborted = Instant::now();
    robot.abort(json!({})).await;

    assert_eq!(robot.closed().await, Some(1000));
    assert!(aborted.elapsed() < Duration::from_secs(4));
    assert_eq!(
        on_record().await?["ended_by_robot"],
        "The Robot gave no reason"
    );
    Ok(())
}

static SILENT_STORAGE: LazyLock<TcpListener> =
    LazyLock::new(|| TcpListener::bind("127.0.0.1:0").expect("a free port"));

fn app_with_silent_storage() -> Application {
    let address = SILENT_STORAGE.local_addr().expect("an address");
    app::testing::configure()
        .with_envs([
            ("AWS_ENDPOINT", format!("http://{address}").as_str()),
            ("AWS_USE_PATH_STYLE_ENDPOINT", "true"),
            ("AWS_BUCKET", "reparo"),
            ("AWS_ACCESS_KEY_ID", "reparo"),
            ("AWS_SECRET_ACCESS_KEY", "reparo"),
        ])
        .create()
}

#[laravel::test(app = app_with_silent_storage)]
async fn an_abort_ends_an_upload_at_once_and_its_screenshot_is_marked_missing(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_acting_graph("Repair the UI.").await;
    let backend = support::serve(&app).await;
    let model = MockModel::from_turns([support::call("wait", "wait-1", json!({"seconds": 0}))]);
    app::testing::use_model(&app, model.clone());
    let mut robot = backend.open(&key).await;
    robot
        .send(Message::text(support::payload().to_string()))
        .await;
    robot.show(Some("a form"), None).await;
    robot.show(None, screenshot()).await;
    let storage = SILENT_STORAGE.try_clone()?;
    let upload = support::soon(laravel::task::spawn_blocking(move || storage.accept())).await??;
    robot.pong().await;

    let aborted = Instant::now();
    robot
        .abort(json!({"error_code": "EnvironmentFailure"}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    assert!(aborted.elapsed() < Duration::from_secs(4));
    drop(upload);
    let record = on_record().await?;
    assert_eq!(record["ended_by_robot"], "EnvironmentFailure");
    assert_eq!(record["statuses"], json!(["failed", "failed"]));
    assert_eq!(record["ended"], true);
    assert_eq!(record["senders"], json!(["backend", "model", "backend"]));
    assert_eq!(screenshots_in_messages().await?, ["missing"]);
    assert_eq!(model.requests().len(), 1);
    Ok(())
}

#[laravel::test]
async fn an_abort_ends_the_wait_before_a_model_is_asked_again(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let throttled = || MockTurn::throttled("Slow down");
    let model = MockModel::from_turns([throttled(), throttled(), support::finish(true, "Done.")]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(None, screenshot()).await;
    support::until_requested(&model, 1).await;

    robot.abort(json!({"error_code": 7})).await;

    assert_eq!(robot.closed().await, Some(1000));
    assert_eq!(on_record().await?["ended_by_robot"], "7");
    assert_eq!(model.requests().len(), 1);
    Ok(())
}

#[laravel::test]
async fn an_abort_before_the_payload_closes_the_connection_and_records_nothing(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    let mut robot = support::serve(&app).await.open(&key).await;

    robot
        .abort(json!({"error_code": "EnvironmentFailure"}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn what_is_kept_of_a_reason_is_bounded_and_can_be_stored(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut robot = ui.hand_over(&MockModel::new()).await;
    robot.receive().await;

    robot
        .abort(json!({"error_code": format!("\0{}", "é".repeat(256)), "error_description": "ü".repeat(4097)}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    assert_eq!(
        on_record().await?["ended_by_robot"],
        format!("{}: {}", "é".repeat(255), "ü".repeat(4096))
    );
    Ok(())
}

#[laravel::test]
async fn a_lost_connection_stops_the_model_call_in_flight(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut provider = Provider::serve_every_model().await;
    let mut robot = ui.hand_over_payload(&support::payload()).await;
    robot.show(None, screenshot()).await;
    let (_, answer) = provider.request().await;

    drop(robot);

    answer.no_longer_awaited().await;
    let record = once_ended().await?;
    assert_eq!(
        record["failure_reason"],
        "The connection to the Robot was lost"
    );
    assert_eq!(record["statuses"], json!(["failed", "failed"]));
    assert_eq!(record["ended_by_robot"], json!(null));
    Ok(())
}

#[laravel::test]
async fn a_robot_that_says_nothing_for_sixty_seconds_is_lost(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut provider = Provider::serve_every_model().await;
    let mut robot = ui.hand_over_payload(&support::payload()).await;
    robot.show(None, screenshot()).await;
    let (_, answer) = provider.request().await;

    support::pass(Duration::from_secs(61)).await;

    answer.no_longer_awaited().await;
    let record = once_ended().await?;
    assert_eq!(
        record["failure_reason"],
        "The Robot sent nothing for 60 seconds"
    );
    assert_eq!(robot.closed().await, None);
    Ok(())
}

#[laravel::test]
async fn the_robot_is_pinged_every_ten_seconds(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    let mut robot = support::serve(&app).await.open(&key).await;
    robot.pong().await;

    for _ in 0..2 {
        support::pass(Duration::from_secs(9)).await;
        robot.pong().await;
        support::pass(Duration::from_secs(1)).await;
        robot.answer_ping().await;
    }
}

#[laravel::test]
async fn a_robot_that_answers_pings_may_take_minutes_to_perform_an_action(app: Application) {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 500, 500), support::finish(true, "Done.")]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(None, screenshot()).await;
    let action = robot.receive().await;

    for _ in 0..12 {
        support::pass(Duration::from_secs(10)).await;
        robot.answer_ping().await;
    }

    robot.answer(&action, None).await;
    robot.show(Some("a menu"), None).await;
    assert_eq!(robot.ending().await.message["type"], "done");
}

#[laravel::test]
async fn a_robot_that_answers_pings_but_shows_no_ui_for_sixty_seconds_is_lost(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut robot = ui.hand_over(&MockModel::new()).await;
    robot.receive().await;

    for _ in 0..5 {
        support::pass(Duration::from_secs(10)).await;
        robot.answer_ping().await;
    }
    assert_eq!(
        on_record().await?["statuses"],
        json!(["running", "running"])
    );
    support::pass(Duration::from_secs(11)).await;

    assert_eq!(
        once_ended().await?["failure_reason"],
        "The Robot left `observe` unanswered for 60 seconds"
    );
    assert_eq!(robot.closed().await, None);
    Ok(())
}

async fn once_ended() -> laravel::Result<Value> {
    support::soon(async {
        loop {
            let record = on_record().await?;
            if record["statuses"][0] != "running" {
                return Ok(record);
            }
            laravel::task::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
}

pub async fn on_record() -> laravel::Result<Value> {
    let record = db::query!(
        "SELECT jsonb_build_object( \
             'ended_by_robot', recoveries.ended_by_robot, \
             'claimed_success', recoveries.claimed_success, \
             'failure_reason', graph_runs.failure_reason, \
             'answer', graph_runs.answer, \
             'step_error', step_runs.error, \
             'statuses', jsonb_build_array(graph_runs.status, step_runs.status), \
             'output', agent_runs.output, \
             'ended', agent_runs.ended_at <= step_runs.ended_at \
                 AND step_runs.ended_at <= graph_runs.ended_at, \
             'senders', (SELECT jsonb_agg(sender ORDER BY id) FROM messages \
                 WHERE agent_run_id = agent_runs.id)) \
         FROM recoveries \
         JOIN graph_runs ON graph_runs.recovery_id = recoveries.id \
         JOIN step_runs ON step_runs.graph_run_id = graph_runs.id \
         JOIN agent_runs ON agent_runs.step_run_id = step_runs.id"
    )
    .scalar::<Value>()
    .await?;
    Ok(record.expect("one run"))
}
