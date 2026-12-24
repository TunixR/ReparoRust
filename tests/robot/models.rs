use futures_util::future::join_all;
use laravel::crypt;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::join;

use crate::provider::{Provider, Request};
use crate::support::{self, Backend};

#[laravel::test]
async fn a_model_keeps_its_client_until_it_changes(app: Application) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    let mut provider = Provider::serve_every_model().await;
    let backend = support::serve(&app).await;

    let first = recover(&backend, &key, &mut provider).await;
    let second = recover(&backend, &key, &mut provider).await;
    let secret = crypt::encrypt_string("sk-1")?;
    db::query!(
        "UPDATE models SET name = 'large-text', reasoning_effort = 'high', api_key = {secret}, \
         updated_at = now()"
    )
    .statement()
    .await?;
    let third = recover(&backend, &key, &mut provider).await;

    assert_eq!(first.body["model"], "small-text");
    assert_eq!(first.body.get("reasoning_effort"), None);
    assert_eq!(first.authorization, "Bearer no-key");
    assert_eq!(second.connection, first.connection);
    assert_eq!(third.body["model"], "large-text");
    assert_eq!(third.body["reasoning_effort"], "high");
    assert_eq!(third.authorization, "Bearer sk-1");
    Ok(())
}

#[laravel::test]
async fn several_robots_are_recovered_at_once(app: Application) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    let mut provider = Provider::serve_every_model().await;
    let backend = support::serve(&app).await;
    let payload = support::payload();
    let hand_overs = (0..4).map(async |_| backend.open(&key).await.hand_over(&payload).await);
    let answers = async {
        let mut answers = Vec::new();
        for _ in 0..4 {
            answers.push(provider.request().await.1);
        }
        let undecided = db::query!("SELECT count(*) FROM recoveries WHERE claimed_success IS NULL")
            .scalar::<i64>()
            .await;
        for answer in answers {
            answer.text("The Pay button is gone.");
        }
        undecided
    };

    let (endings, undecided) = join!(join_all(hand_overs), answers);

    assert_eq!(undecided?, Some(4));
    for ending in endings {
        assert_eq!(ending.message["type"], "done", "{}", ending.message);
    }
    let messages = db::query!(
        "SELECT jsonb_agg(messages) FROM (SELECT count(m.id) AS messages FROM recoveries r \
         JOIN agent_runs ar ON ar.recovery_id = r.id JOIN messages m ON m.agent_run_id = ar.id \
         GROUP BY r.id) AS counted"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(messages, Some(json!([2, 2, 2, 2])));
    Ok(())
}

#[laravel::test]
async fn editing_the_configuration_leaves_a_running_recovery_as_it_was(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    let outputs = support::failure_report();
    support::make_recovery_graph_of("Say what went wrong.", json!({}), Some(outputs.clone())).await;
    let secret = crypt::encrypt_string("sk-1")?;
    db::query!("UPDATE models SET api_key = {secret}, input_price = 0.25, output_price = 1.5")
        .statement()
        .await?;
    db::query!("UPDATE graphs SET max_steps = 10")
        .statement()
        .await?;
    let mut provider = Provider::serve_every_model().await;
    let backend = support::serve(&app).await;
    let robot = backend.open(&key).await;
    let payload = support::payload();
    let answers = async {
        let (_, first) = provider.request().await;
        db::query!("DELETE FROM graphs").statement().await?;
        db::query!("UPDATE agents SET prompt = 'Say nothing.', outputs = NULL")
            .statement()
            .await?;
        db::query!(
            "UPDATE models SET name = 'large-text', input_price = 9, output_price = 9, \
             api_key = NULL, updated_at = now()"
        )
        .statement()
        .await?;
        first.text("The Pay button is gone.");
        let (second, answer) = provider.request().await;
        answer.report(&json!({"failure": "Pay moved"}));
        Ok::<_, laravel::Error>(second)
    };

    let (ending, second) = join!(robot.hand_over(&payload), answers);

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let second = second?;
    assert_eq!(second.body["model"], "small-text");
    assert_eq!(second.authorization, "Bearer sk-1");
    assert_eq!(second.body["tools"][0]["function"]["parameters"], outputs);
    let copy = db::query!("SELECT configuration FROM graph_runs WHERE graph_id IS NULL")
        .scalar::<Value>()
        .await?
        .expect("the copy outlives its graph");
    assert_eq!(copy["name"], "UI Recovery");
    assert_eq!(copy["max_steps"], 10);
    let step = &copy["steps"][0];
    assert_eq!(step["name"], "infer");
    let agent = &step["agent"];
    assert_eq!(agent["prompt"], "Say what went wrong.");
    assert_eq!(agent["outputs"], outputs);
    let model = &agent["model"];
    assert_eq!(model["name"], "small-text");
    assert_eq!(model["input_price"], "0.250000");
    assert_eq!(model["output_price"], "1.500000");
    assert_eq!(model.get("api_key"), None);
    Ok(())
}

async fn recover(backend: &Backend, key: &str, provider: &mut Provider) -> Request {
    let robot = backend.open(key).await;
    let payload = support::payload();
    let answered = async {
        let (request, answer) = provider.request().await;
        answer.text("The Pay button is gone.");
        request
    };
    let (ending, request) = join!(robot.hand_over(&payload), answered);
    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    request
}
