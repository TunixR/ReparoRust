use std::time::Duration;

use app::testing::use_model;
use laravel::db::{self, seeder};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::MockModel;

use crate::support;

#[seeder]
async fn tools_of_an_older_reparo() -> laravel::Result<()> {
    db::query!(
        "INSERT INTO tools (id, name, description, role, gone_at) VALUES \
             (uuidv7(), 'open_door', 'Opens a door', 'names_the_continuation', NULL), \
             (uuidv7(), 'set_continuation', 'Old words', 'names_the_continuation', '2026-12-01')"
    )
    .statement()
    .await?;
    Ok(())
}

fn upgraded() -> Application {
    app::testing::configure()
        .seed_once(tools_of_an_older_reparo)
        .create()
}

#[laravel::test(app = upgraded)]
async fn the_tools_on_record_follow_the_ones_reparo_has_once_it_serves(
    app: Application,
) -> laravel::Result<()> {
    support::add_robot_key(&app, "invoices").await;
    let before_serving = tools_on_record().await?;

    let serving = async { app.command_args(["serve", "--port", "0"]).await };
    let started = async {
        while app.host().is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        stopped = serving => panic!("the server stopped: {}", stopped.output()),
        () = started => {}
    }

    let role = "names_the_continuation";
    let left_alone = json!([
        {"name": "open_door", "role": role, "gone": false, "outdated": false},
        {"name": "set_continuation", "role": role, "gone": true, "outdated": true}
    ]);
    let followed = json!([
        {"name": "open_door", "role": role, "gone": true, "outdated": false},
        {"name": "set_continuation", "role": role, "gone": false, "outdated": false}
    ]);
    assert_eq!(before_serving, Some(left_alone));
    assert_eq!(tools_on_record().await?, Some(followed));
    Ok(())
}

async fn tools_on_record() -> laravel::Result<Option<Value>> {
    db::query!(
        "SELECT jsonb_agg(jsonb_build_object('name', name, 'role', role, \
             'gone', gone_at IS NOT NULL, 'outdated', description = 'Old words') ORDER BY name) \
         FROM tools"
    )
    .scalar::<Value>()
    .await
}

#[laravel::test(app = upgraded)]
async fn a_graph_whose_agent_may_call_a_gone_tool_does_not_run(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    support::add_step("repair", json!({}), json!({}), None).await;
    support::add_transition("infer", "repair", 1, None).await;
    support::grant_tool("repair agent", "open_door", 1, false).await;
    let model = MockModel::from_turns(["The Pay button is gone."]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    assert_eq!(model.requests().len(), 0);
    let kept = db::query!("SELECT jsonb_build_array(failure_reason, answer) FROM graph_runs")
        .scalar::<Value>()
        .await?;
    let reason = "The agent `repair agent` may call `open_door`, a tool that Reparo no longer has";
    assert_eq!(kept, Some(json!([reason, ending.message])));
    Ok(())
}
