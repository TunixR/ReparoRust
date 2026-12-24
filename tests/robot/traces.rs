use app::testing::use_model;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::ModelError;
use strands::testing::{MockModel, MockTurn};

use crate::support;

#[laravel::test]
async fn the_trace_shows_what_ran_and_every_message(app: Application) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph_of(
        "Repair {{process_name}}.",
        json!({"process_name": {"type": "string"}}),
        Some(support::failure_report()),
    )
    .await;
    use_model(
        &app,
        MockModel::from_turns([
            MockTurn::text("The Pay button is gone."),
            support::report(json!({"failure": "Pay moved"})),
        ]),
    );

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let trace = trace().await?;
    assert_eq!(
        trace["runs"],
        json!([{
            "graph": "UI Recovery",
            "status": "completed",
            "failure_reason": "No agent named a Task to continue from",
            "position": 0,
            "step": "infer",
            "step_status": "completed",
            "error": null,
            "agent": "Recovery Inferer",
            "inputs": {"process_name": "Pay supplier invoices"},
            "output": {"failure": "Pay moved"},
            "ended_in_order": true
        }])
    );
    let messages = trace["messages"].as_array().unwrap();
    let senders: Vec<_> = messages.iter().map(|message| &message["sender"]).collect();
    assert_eq!(senders, ["backend", "model", "backend", "model", "backend"]);
    assert_eq!(
        messages[0]["content"],
        json!([{"text": "Repair Pay supplier invoices."}])
    );
    assert_eq!(
        messages[1]["content"],
        json!([{"text": "The Pay button is gone."}])
    );
    assert_eq!(
        messages[3]["content"][0]["toolUse"]["input"],
        json!({"failure": "Pay moved"})
    );
    assert_eq!(
        messages[4]["content"][0]["toolResult"]["toolUseId"],
        "report-1"
    );
    assert_eq!(trace["sent_in_order"], true);
    assert_eq!(trace["key_versions"], json!([7]));
    Ok(())
}

#[laravel::test]
async fn a_model_that_fails_ends_the_recovery_with_the_reason_in_its_trace(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    let refused = || ModelError::new("The provider is down").into();
    use_model(&app, MockModel::from_turns([MockTurn::error(refused)]));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.close_code, 1011);
    assert_eq!(
        ending.message,
        json!({
            "type": "error",
            "code": "INTERNAL_ERROR",
            "content": "Reparo failed to recover the run"
        })
    );
    let trace = trace().await?;
    let run = &trace["runs"][0];
    assert_eq!(run["status"], "failed");
    assert_eq!(run["failure_reason"], "The provider is down");
    assert_eq!(run["step_status"], "failed");
    assert_eq!(run["error"], "The provider is down");
    assert_eq!(run["output"], json!(null));
    assert_eq!(run["ended_in_order"], true);
    let claimed = db::query!("SELECT claimed_success FROM recoveries")
        .scalar::<bool>()
        .await?;
    assert_eq!(claimed, Some(false));
    Ok(())
}

#[laravel::test]
async fn an_agent_that_never_reports_its_outputs_fails_with_every_reply_in_its_trace(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    let outputs = Some(support::failure_report());
    support::make_recovery_graph_of("Say what went wrong.", json!({}), outputs).await;
    let replies = ["The Pay button is gone.", "It moved.", "It moved, I said."];
    use_model(&app, MockModel::from_turns(replies));

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    let trace = trace().await?;
    assert_eq!(trace["runs"][0]["status"], "failed");
    let from_model: Vec<_> = trace["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["sender"] == "model")
        .map(|message| &message["content"][0]["text"])
        .collect();
    assert_eq!(from_model, replies);
    Ok(())
}

#[laravel::test]
async fn a_recovery_graph_without_a_first_step_fails_the_recovery(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_graph("UI Recovery", true, true).await;

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["code"], "INTERNAL_ERROR");
    let reason = db::query!("SELECT failure_reason FROM graph_runs WHERE status = 'failed'")
        .scalar::<String>()
        .await?;
    assert_eq!(
        reason.as_deref(),
        Some("The Recovery graph has no first step")
    );
    Ok(())
}

async fn trace() -> laravel::Result<Value> {
    let trace = db::query!(
        "SELECT jsonb_build_object( \
             'runs', (SELECT jsonb_agg(jsonb_build_object( \
                 'graph', g.name, 'status', gr.status, 'failure_reason', gr.failure_reason, \
                 'position', sr.position, 'step', sr.step_name, 'step_status', sr.status, \
                 'error', sr.error, 'agent', a.name, 'inputs', ar.inputs, 'output', ar.output, \
                 'ended_in_order', gr.started_at <= sr.started_at \
                     AND sr.started_at <= ar.started_at AND ar.started_at < ar.ended_at \
                     AND ar.ended_at <= sr.ended_at AND sr.ended_at <= gr.ended_at)) \
                 FROM recoveries r JOIN graph_runs gr ON gr.recovery_id = r.id \
                 JOIN graphs g ON g.id = gr.graph_id \
                 JOIN step_runs sr ON sr.graph_run_id = gr.id \
                 JOIN agent_runs ar ON ar.step_run_id = sr.id AND ar.recovery_id = r.id \
                 JOIN agents a ON a.id = ar.agent_id), \
             'messages', (SELECT jsonb_agg(jsonb_build_object( \
                 'sender', sender, 'content', content) ORDER BY position) FROM messages), \
             'sent_in_order', (SELECT bool_and(in_order) FROM (SELECT sent_at > \
                 lag(sent_at, 1, '-infinity') OVER (ORDER BY position) AS in_order \
                 FROM messages) AS sent), \
             'key_versions', (SELECT jsonb_agg(DISTINCT uuid_extract_version(id)) FROM ( \
                 SELECT id FROM graph_runs UNION ALL SELECT id FROM step_runs \
                 UNION ALL SELECT id FROM agent_runs UNION ALL SELECT id FROM messages \
                 UNION ALL SELECT id FROM recoveries) AS keys))"
    )
    .scalar::<Value>()
    .await?;
    Ok(trace.expect("a Trace"))
}
