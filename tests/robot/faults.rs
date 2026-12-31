use std::time::{Duration, Instant};

use app::testing::use_model;
use futures_util::stream::{self, BoxStream, StreamExt};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::models::streaming::ModelStreamEvent;
use strands::models::{BaseModelConfig, Model, ModelRequest};
use strands::testing::{MockModel, MockTurn};

use crate::robot_gone::on_record;
use crate::support::{self, assert_told_it_failed};
use crate::ui::{Ui, click, screenshot};

struct Panicking;

impl Model for Panicking {
    fn stream(&self, _: ModelRequest) -> BoxStream<'static, strands::Result<ModelStreamEvent>> {
        stream::once(async { panic!("the reply is upside down") }).boxed()
    }

    fn get_config(&self) -> BaseModelConfig {
        BaseModelConfig::default()
    }

    fn update_config(&self, _: BaseModelConfig) -> strands::Result<()> {
        Ok(())
    }
}

async fn refuse(when: &str, table: &str, condition: &str) {
    support::statements(format!(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'the disk is full'; END $$; \
         CREATE TRIGGER refuse BEFORE {when} ON {table} FOR EACH ROW \
         WHEN ({condition}) EXECUTE FUNCTION refuse()"
    ))
    .await;
}

fn assert_failed(record: &Value, reason: &str) {
    assert_eq!(record["statuses"], json!(["failed", "failed"]), "{record}");
    assert_eq!(record["claimed_success"], false);
    assert_eq!(record["ended"], true, "{record}");
    for told in [&record["failure_reason"], &record["step_error"]] {
        let told = told.as_str().expect("a reason");
        assert!(told.contains(reason), "`{told}` doesn't say `{reason}`");
    }
}

#[laravel::test]
async fn a_panic_ends_its_recovery_and_leaves_the_others_alone(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 500, 500), support::finish(true, "Done.")]);
    let mut other = ui.hand_over(&model).await;
    other.show(None, screenshot()).await;
    let action = other.receive().await;

    use_model(&app, Panicking);
    let mut robot = ui.hand_over_payload(&support::payload()).await;
    robot.show(None, screenshot()).await;

    assert_told_it_failed(&robot.ending().await);
    other.answer(&action, None).await;
    other.show(Some("a menu"), None).await;
    assert_eq!(other.ending().await.message["type"], "done");
    Ok(())
}

#[laravel::test]
async fn a_panic_is_recorded_as_the_reason_the_recovery_failed(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    use_model(&app, Panicking);
    let mut robot = ui.hand_over_payload(&support::payload()).await;
    robot.show(None, screenshot()).await;

    let ending = robot.ending().await;

    assert_told_it_failed(&ending);
    let record = on_record().await?;
    assert_failed(&record, "the reply is upside down");
    assert_eq!(record["answer"], ending.message);
    Ok(())
}

#[laravel::test]
async fn an_action_that_cant_be_recorded_is_not_asked_for(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    refuse("INSERT", "performed_actions", "true").await;
    let model = MockModel::from_turns([click("a", 500, 500)]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(None, screenshot()).await;

    assert_told_it_failed(&robot.ending().await);
    assert_failed(&on_record().await?, "the disk is full");
    let actions = db::query!("SELECT count(*) FROM performed_actions")
        .scalar::<i64>()
        .await?;
    assert_eq!(actions, Some(0));
    assert_eq!(model.requests().len(), 1);
    Ok(())
}

#[laravel::test]
async fn a_reply_that_postgres_refuses_ends_the_recovery(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut robot = ui
        .hand_over(&MockModel::from_turns([MockTurn::text("\0")]))
        .await;
    robot.show(None, screenshot()).await;

    assert_told_it_failed(&robot.ending().await);
    assert_failed(&on_record().await?, "Unicode");
    Ok(())
}

#[laravel::test]
async fn an_ending_that_postgres_refuses_becomes_a_failure(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    refuse("UPDATE", "graph_runs", "NEW.status = 'completed'").await;
    let mut robot = ui
        .hand_over(&MockModel::from_turns([support::finish(true, "Done.")]))
        .await;
    robot.show(None, screenshot()).await;

    let ending = robot.ending().await;

    assert_told_it_failed(&ending);
    let record = on_record().await?;
    assert_eq!(record["answer"], ending.message);
    assert_eq!(record["statuses"], json!(["failed", "completed"]));
    assert_eq!(record["claimed_success"], false);
    let reason = record["failure_reason"].as_str().expect("a reason");
    assert!(reason.contains("the disk is full"), "{reason}");
    Ok(())
}

#[laravel::test]
async fn the_robot_is_told_even_when_no_ending_can_be_written(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    refuse("UPDATE", "graph_runs", "NEW.status <> 'running'").await;
    let mut robot = ui
        .hand_over(&MockModel::from_turns([support::finish(true, "Done.")]))
        .await;
    robot.show(None, screenshot()).await;

    assert_told_it_failed(&robot.ending().await);
    assert_eq!(on_record().await?["statuses"][0], "running");
    Ok(())
}

#[laravel::test]
async fn an_abort_that_postgres_refuses_to_end_is_still_recorded_as_the_robots(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    refuse(
        "UPDATE",
        "graph_runs",
        "NEW.failure_reason LIKE 'The Robot ended%'",
    )
    .await;
    let mut robot = ui
        .hand_over(&MockModel::from_turns([support::finish(true, "Done.")]))
        .await;
    robot.receive().await;

    robot
        .abort(json!({"error_code": "Stopped", "error_description": "By hand"}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    let record = on_record().await?;
    assert_eq!(record["ended_by_robot"], "Stopped: By hand");
    assert_eq!(record["statuses"], json!(["failed", "failed"]));
    Ok(())
}

#[laravel::test]
async fn the_robot_is_told_even_when_postgres_never_answers(app: Application) {
    let ui = Ui::set_up(&app).await;
    support::statements(
        "CREATE FUNCTION hang() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN PERFORM pg_sleep(12); RETURN NEW; END $$; \
         CREATE TRIGGER hang BEFORE UPDATE ON recoveries \
         FOR EACH ROW EXECUTE FUNCTION hang()"
            .into(),
    )
    .await;
    let mut robot = ui
        .hand_over(&MockModel::from_turns([support::finish(true, "Done.")]))
        .await;
    robot.show(None, screenshot()).await;
    let shown = Instant::now();

    assert_told_it_failed(&robot.ending().await);
    assert!(shown.elapsed() < Duration::from_secs(12));
}

#[laravel::test]
async fn a_run_that_cant_be_recorded_whole_is_refused_and_leaves_nothing(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    refuse("INSERT", "graph_runs", "true").await;

    let robot = ui.hand_over(&MockModel::new()).await;

    assert_told_it_failed(&robot.ending().await);
    assert_eq!(support::recoveries().await, 0);
    Ok(())
}
