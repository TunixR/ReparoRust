use app::testing::use_model;
use laravel::testing::prelude::*;
use serde_json::json;
use strands::testing::{MockModel, MockTurn};

use crate::support;

#[laravel::test]
async fn an_agent_gets_its_prompt_filled_and_its_other_inputs_after_it(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph_of(
        "Repair {{process_name}} for {{someone}}.",
        json!({"os": {"type": "string"}, "process_name": {"type": "string"}, "variables": {"type": "object"}}),
        None,
    )
    .await;
    let model = MockModel::from_turns(["The Pay button is gone."]);
    use_model(&app, model.clone());
    let mut payload = support::payload();
    payload["process_name"] = json!("{{os}} invoices");

    let ending = support::hand_over(&app, &key, &payload).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let requests = model.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        serde_json::to_value(&requests[0].messages[0].content).unwrap(),
        json!([{"text": "Repair {{os}} invoices for {{someone}}.\n\
                         os: Linux\n\
                         variables: {\"invoice\":\"INV-7\",\"attempts\":2}"}])
    );
}

#[laravel::test]
async fn an_agent_with_outputs_runs_once_more_to_report_them(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph_of(
        "Say what went wrong.",
        json!({}),
        Some(support::failure_report()),
    )
    .await;
    let model = MockModel::from_turns([
        MockTurn::text("The Pay button is gone."),
        support::report(json!({"failure": "Pay moved"})),
    ]);
    use_model(&app, model.clone());

    let ending = support::hand_over(&app, &key, &support::payload()).await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].tool_specs.is_empty());
    let texts: Vec<_> = requests[1]
        .messages
        .iter()
        .map(|message| message.text())
        .collect();
    assert_eq!(
        texts,
        [
            "Say what went wrong.",
            "The Pay button is gone.",
            "Given our conversation so far, please provide a report using structured output with the \
             given tool."
        ]
    );
    assert_eq!(requests[1].tool_specs.len(), 1);
}
