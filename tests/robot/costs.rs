use std::time::Duration;

use app::testing::use_model;
use laravel::db;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::ModelError;
use strands::models::streaming::Usage;
use strands::testing::{MockModel, MockTurn};
use tokio_tungstenite::tungstenite::Message;

use crate::robot_gone::on_record;
use crate::support::{self, Backend, Robot};

const PUBLISHED: &str = "https://openrouter.ai/api/v1/model/qwen/qwen3.5-35b-a3b";

#[laravel::test]
async fn an_agent_costs_what_all_its_replies_used_at_the_prices_of_its_model(
    app: Application,
) -> laravel::Result<()> {
    let key = make_reporting_graph(&app).await?;
    let report = support::report(json!({"failure": "Pay moved"}));
    use_model(
        &app,
        MockModel::from_turns([
            MockTurn::text("The Pay button is gone.").with_usage(Usage::new(4000, 1500, 5500)),
            report.with_usage(Usage::new(6000, 500, 6500)),
        ]),
    );

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(
        costs().await?,
        json!([{
            "input_tokens": 10_000, "cached_input_tokens": 0, "output_tokens": 2_000,
            "input_price": "3", "cached_input_price": "3", "output_price": "15",
            "cost": "0.06"
        }])
    );
    Ok(())
}

#[laravel::test]
async fn cached_tokens_count_at_the_input_price_of_a_model_priced_by_hand(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    price_by_hand().await?;

    recover(&support::serve(&app).await, &app, &key).await;

    assert_eq!(
        costs().await?,
        json!([mostly_cached(Some(["3", "3", "15", "0.06"]))])
    );
    Ok(())
}

#[laravel::test]
async fn an_agent_that_fails_keeps_what_it_cost_until_then(
    app: Application,
) -> laravel::Result<()> {
    let refused = MockTurn::error(|| ModelError::new("The provider is down").into());
    let key = make_reporting_graph(&app).await?;

    let costs = costs_once_cut_short_by(&app, &key, refused).await?;

    assert_eq!(
        costs,
        json!([mostly_cached(Some(["3", "3", "15", "0.06"]))])
    );
    Ok(())
}

#[laravel::test]
async fn an_agent_stopped_at_its_deadline_keeps_what_it_cost_until_then(
    app: Application,
) -> laravel::Result<()> {
    let too_late = MockTurn::text("Too late.").with_delay(Duration::from_secs(60));
    let key = make_reporting_graph(&app).await?;
    db::query!("UPDATE graphs SET step_timeout_seconds = 0.5")
        .statement()
        .await?;

    let costs = costs_once_cut_short_by(&app, &key, too_late).await?;

    assert_eq!(
        costs,
        json!([mostly_cached(Some(["3", "3", "15", "0.06"]))])
    );
    Ok(())
}

#[laravel::test]
async fn an_agent_stopped_by_an_abort_keeps_what_it_cost_until_then(
    app: Application,
) -> laravel::Result<()> {
    let (mut robot, _) = robot_while_the_report_is_written(&app).await?;

    robot
        .abort(json!({"error_code": "EnvironmentFailure"}))
        .await;

    assert_eq!(robot.closed().await, Some(1000));
    assert_cut_short_with_its_cost(json!(["backend", "model", "backend"])).await
}

#[laravel::test]
async fn an_agent_that_an_abort_cant_stop_in_time_keeps_what_it_cost_until_then(
    app: Application,
) -> laravel::Result<()> {
    let (mut robot, report_takes) = robot_while_the_report_is_written(&app).await?;
    let moment = Duration::from_millis(50);
    make_the_next_message_slow_to_write().await?;

    support::pass(report_takes).await;
    laravel::task::sleep(moment).await;
    robot
        .abort(json!({"error_code": "EnvironmentFailure"}))
        .await;
    laravel::task::sleep(moment).await;
    support::pass(Duration::from_secs(5)).await;

    assert_eq!(robot.closed().await, Some(1000));
    let senders = json!(["backend", "model", "backend", "model"]);
    assert_cut_short_with_its_cost(senders).await
}

async fn make_the_next_message_slow_to_write() -> laravel::Result<()> {
    db::query!(
        "CREATE FUNCTION pg_temp.write_slowly() RETURNS trigger LANGUAGE plpgsql \
         AS 'BEGIN PERFORM pg_sleep(0.5); RETURN NEW; END'"
    )
    .statement()
    .await?;
    db::query!(
        "CREATE TRIGGER write_slowly BEFORE INSERT ON messages \
         FOR EACH ROW EXECUTE FUNCTION pg_temp.write_slowly()"
    )
    .statement()
    .await?;
    Ok(())
}

async fn robot_while_the_report_is_written(
    app: &Application,
) -> laravel::Result<(Robot, Duration)> {
    let takes = Duration::from_secs(30);
    let report = support::report(json!({"failure": "Pay moved"})).with_delay(takes);
    let model = MockModel::from_turns([mostly_cached_reply(), report]);
    let key = make_reporting_graph(app).await?;
    use_model(app, model.clone());
    let mut robot = support::serve(app).await.open(&key).await;
    robot
        .send(Message::text(support::payload().to_string()))
        .await;
    support::until_requested(&model, 2).await;
    Ok((robot, takes))
}

async fn assert_cut_short_with_its_cost(senders: Value) -> laravel::Result<()> {
    let record = on_record().await?;
    assert_eq!(record["ended"], true, "{record}");
    assert_eq!(record["ended_by_robot"], "EnvironmentFailure");
    assert_eq!(record["senders"], senders);
    assert_eq!(
        costs().await?,
        json!([mostly_cached(Some(["3", "3", "15", "0.06"]))])
    );
    Ok(())
}

#[laravel::test]
async fn a_model_without_a_price_has_an_unknown_cost(app: Application) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;

    recover(&support::serve(&app).await, &app, &key).await;

    assert_eq!(costs().await?, json!([mostly_cached(None)]));
    Ok(())
}

#[laravel::test]
async fn cached_tokens_count_at_the_price_published_for_them(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_on_openrouter().await?;
    let http = client::fake()
        .with(
            PUBLISHED,
            pricing(json!({
                "prompt": "0.000003", "completion": "0.000015", "input_cache_read": "0.0000003"
            })),
        )
        .prevent_stray_requests();

    recover(&support::serve(&app).await, &app, &key).await;

    assert_eq!(
        costs().await?,
        json!([mostly_cached(Some(["3", "0.3", "15", "0.0384"]))])
    );
    http.assert_sent_count(1);
    Ok(())
}

#[laravel::test]
async fn a_published_price_is_kept_for_an_hour_and_stands_in_when_it_cant_be_read_again(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_on_openrouter().await?;
    let http = client::fake()
        .with(
            PUBLISHED,
            client::sequence()
                .push(pricing(
                    json!({"prompt": "0.000003", "completion": "0.000015"}),
                ))
                .push(503)
                .push(client::failed_connection())
                .push(json!({"data": {}}))
                .push(pricing(
                    json!({"prompt": "0.000001", "completion": "0.000005"}),
                )),
        )
        .prevent_stray_requests();
    let backend = support::serve(&app).await;

    recover(&backend, &app, &key).await;
    app.travel(59.minutes());
    recover(&backend, &app, &key).await;
    http.assert_sent_count(1);
    app.travel(2.minutes());
    for _ in 0..4 {
        recover(&backend, &app, &key).await;
    }

    http.assert_sent_count(5);
    let costs = costs().await?;
    let costs = costs
        .as_array()
        .expect("costs")
        .iter()
        .map(|run| &run["cost"]);
    assert_eq!(
        costs.collect::<Vec<_>>(),
        ["0.06", "0.06", "0.06", "0.06", "0.06", "0.02"]
    );
    Ok(())
}

#[laravel::test]
async fn a_published_price_that_was_never_read_or_isnt_fixed_leaves_the_cost_unknown(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    make_graph_on_openrouter().await?;
    let http = client::fake()
        .with(
            PUBLISHED,
            client::sequence()
                .push(404)
                .push(pricing(json!({"prompt": "-1", "completion": "-1"}))),
        )
        .prevent_stray_requests();
    let backend = support::serve(&app).await;

    for _ in 0..3 {
        recover(&backend, &app, &key).await;
    }

    let unknown = mostly_cached(None);
    assert_eq!(costs().await?, json!([unknown, unknown, unknown]));
    http.assert_sent_count(2);
    Ok(())
}

async fn make_reporting_graph(app: &Application) -> laravel::Result<String> {
    let key = support::add_robot_key(app, "invoices").await;
    let outputs = Some(support::failure_report());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), outputs).await;
    price_by_hand().await?;
    Ok(key)
}

async fn costs_once_cut_short_by(
    app: &Application,
    key: &str,
    turn: MockTurn,
) -> laravel::Result<Value> {
    use_model(app, MockModel::from_turns([mostly_cached_reply(), turn]));

    let ending = support::hand_over(app, key, &support::payload()).await;

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    costs().await
}

async fn recover(backend: &Backend, app: &Application, key: &str) {
    use_model(app, MockModel::from_turns([mostly_cached_reply()]));
    let robot = backend.open(key).await;
    let ending = robot.hand_over(&support::payload()).await;
    assert_eq!(ending.message["type"], "done", "{}", ending.message);
}

fn mostly_cached_reply() -> MockTurn {
    let usage = Usage::new(10_000, 2_000, 12_000).with_cache_read_input_tokens(8_000);
    MockTurn::text("The Pay button is gone.").with_usage(usage)
}

fn mostly_cached(prices_and_cost: Option<[&str; 4]>) -> Value {
    let [input_price, cached_input_price, output_price, cost] =
        prices_and_cost.map_or([None; 4], |known| known.map(Some));
    json!({
        "input_tokens": 10_000, "cached_input_tokens": 8_000, "output_tokens": 2_000,
        "input_price": input_price, "cached_input_price": cached_input_price,
        "output_price": output_price, "cost": cost
    })
}

fn pricing(pricing: Value) -> Value {
    json!({"data": {"id": "qwen/qwen3.5-35b-a3b", "pricing": pricing}})
}

async fn price_by_hand() -> laravel::Result<()> {
    db::query!("UPDATE models SET input_price = 3, output_price = 15")
        .statement()
        .await?;
    Ok(())
}

async fn make_graph_on_openrouter() -> laravel::Result<()> {
    support::make_recovery_graph().await;
    db::query!("UPDATE models SET provider = 'openrouter', name = 'qwen/qwen3.5-35b-a3b'")
        .statement()
        .await?;
    Ok(())
}

async fn costs() -> laravel::Result<Value> {
    let costs = db::query!(
        "SELECT jsonb_agg(jsonb_build_object( \
             'input_tokens', input_tokens, 'cached_input_tokens', cached_input_tokens, \
             'output_tokens', output_tokens, 'input_price', trim_scale(input_price)::text, \
             'cached_input_price', trim_scale(cached_input_price)::text, \
             'output_price', trim_scale(output_price)::text, 'cost', trim_scale(cost)::text) \
             ORDER BY started_at) \
         FROM agent_runs"
    )
    .scalar::<Value>()
    .await?;
    Ok(costs.expect("agent runs"))
}
