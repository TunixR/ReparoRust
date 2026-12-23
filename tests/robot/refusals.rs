use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::support::{self, Ending};

async fn hand_over(app: &Application, payload: &Value) -> Ending {
    let key = support::add_robot_key(app, "invoices").await;
    let backend = support::serve(app).await;
    backend.open(&key).await.hand_over(payload).await
}

fn assert_refused(ending: &Ending, code: &str, close_code: u16, reason: &[&str]) {
    assert_eq!(ending.message["type"], "error", "{}", ending.message);
    assert_eq!(ending.message["code"], code, "{}", ending.message);
    assert_eq!(ending.close_code, close_code);
    let content = ending.message["content"].as_str().expect("a reason");
    for part in reason {
        assert!(content.contains(part), "`{content}` doesn't say `{part}`");
    }
}

fn with(changes: impl FnOnce(&mut Value)) -> Value {
    let mut payload = support::payload();
    changes(&mut payload);
    payload
}

#[laravel::test]
async fn a_run_in_another_contract_version_is_refused_naming_both_versions(app: Application) {
    support::make_recovery_graph().await;
    let sent: [(Value, &str); 5] = [
        (json!(3), "version 3"),
        (json!("4"), "version \"4\""),
        (json!(4.0), "version 4.0"),
        (json!(true), "version true"),
        (json!(null), "version null"),
    ];
    for (version, named) in sent {
        let payload = with(|payload| payload["contract_version"] = version);

        let ending = hand_over(&app, &payload).await;

        assert_refused(
            &ending,
            "UNSUPPORTED_CONTRACT_VERSION",
            1003,
            &["version 4", named],
        );
    }
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_run_without_a_contract_version_is_refused_before_anything_else(app: Application) {
    let payload = with(|payload| {
        let payload = payload.as_object_mut().unwrap();
        payload.remove("contract_version");
        payload.remove("model");
    });

    let ending = hand_over(&app, &payload).await;

    assert_refused(
        &ending,
        "UNSUPPORTED_CONTRACT_VERSION",
        1003,
        &["version 4", "version none"],
    );
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_run_that_isnt_json_is_refused(app: Application) {
    support::make_recovery_graph().await;
    let key = support::add_robot_key(&app, "invoices").await;
    let mut robot = support::serve(&app).await.open(&key).await;

    robot.send(Message::text("{not json")).await;
    let ending = robot.ending().await;

    assert_refused(&ending, "INVALID_RECOVERY_PAYLOAD", 1003, &["not JSON"]);
}

#[laravel::test]
async fn a_run_sent_as_a_binary_frame_is_refused(app: Application) {
    support::make_recovery_graph().await;
    let key = support::add_robot_key(&app, "invoices").await;
    let mut robot = support::serve(&app).await.open(&key).await;

    robot
        .send(Message::binary(support::payload().to_string().into_bytes()))
        .await;
    let ending = robot.ending().await;

    assert_refused(&ending, "INVALID_RECOVERY_PAYLOAD", 1003, &["text frame"]);
}

#[laravel::test]
async fn a_run_without_its_process_model_is_refused_saying_what_is_missing(app: Application) {
    support::make_recovery_graph().await;
    let payload = with(|payload| {
        payload.as_object_mut().unwrap().remove("model");
    });

    let ending = hand_over(&app, &payload).await;

    assert_refused(
        &ending,
        "INVALID_RECOVERY_PAYLOAD",
        1003,
        &["missing field `model`"],
    );
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_run_with_a_field_the_contract_doesnt_have_is_refused(app: Application) {
    support::make_recovery_graph().await;
    let payload = with(|payload| payload["capabilities"] = json!({"modalities": ["vision"]}));

    let ending = hand_over(&app, &payload).await;

    assert_refused(
        &ending,
        "INVALID_RECOVERY_PAYLOAD",
        1003,
        &["unknown field `capabilities`"],
    );
}

#[laravel::test]
async fn a_wrong_field_deep_in_the_run_is_refused_with_its_place(app: Application) {
    support::make_recovery_graph().await;
    let payload = with(|payload| payload["ui_log"][0]["timestamp"] = json!("yesterday"));

    let ending = hand_over(&app, &payload).await;

    assert_refused(
        &ending,
        "INVALID_RECOVERY_PAYLOAD",
        1003,
        &["ui_log[0].timestamp", "ISO-8601"],
    );
}

fn definition(name: &str, input_schema: Value) -> Value {
    json!({"name": name, "description": "Does something on the UI.", "input_schema": input_schema})
}

fn closed(properties: Value) -> Value {
    json!({"type": "object", "properties": properties, "additionalProperties": false})
}

async fn assert_each_unusable(app: &Application, cases: Vec<(Vec<Value>, &str, &str)>) {
    support::make_recovery_graph().await;
    for (definitions, named, rule) in cases {
        let payload = with(|payload| payload["recovery_actions"] = Value::from(definitions));

        let ending = hand_over(app, &payload).await;

        assert_refused(&ending, "INVALID_RECOVERY_PAYLOAD", 1003, &[named, rule]);
    }
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_recovery_action_whose_name_the_backend_cant_offer_is_refused(app: Application) {
    let long_name = "a".repeat(65);
    let any = || closed(json!({}));
    let cases = vec![
        (
            vec![definition("wait", any())],
            "`wait`",
            "backend's own tools",
        ),
        (
            vec![definition("finished", any())],
            "`finished`",
            "backend's own tools",
        ),
        (
            vec![definition("alter_variable", any())],
            "`alter_variable`",
            "backend's own tools",
        ),
        (
            vec![definition("set_continuation", any())],
            "`set_continuation`",
            "backend's own tools",
        ),
        (
            vec![definition("press key", any())],
            "`press key`",
            "only letters, numbers",
        ),
        (vec![definition("", any())], "``", "1 to 64"),
        (
            vec![definition(&long_name, any())],
            long_name.as_str(),
            "1 to 64",
        ),
        (
            vec![definition("click", any()), definition("click", any())],
            "`click`",
            "same name",
        ),
    ];

    assert_each_unusable(&app, cases).await;
}

#[laravel::test]
async fn a_recovery_action_whose_inputs_providers_dont_accept_is_refused(app: Application) {
    let schemas = [
        (
            json!({"type": "object", "properties": {}}),
            r#"input_schema: "additionalProperties" is a required property"#,
        ),
        (
            json!({"type": "object", "properties": {}, "additionalProperties": true}),
            "input_schema/additionalProperties: false was expected",
        ),
        (
            closed(json!({"text": {"$ref": "#/defs/text"}})),
            r#"properties/text: "type" is a required property"#,
        ),
        (
            closed(json!({"text": {"type": "string", "anyOf": [{"type": "string"}]}})),
            "properties/text: Additional properties are not allowed ('anyOf'",
        ),
        (
            closed(json!({"text": {"type": ["string", "null"]}})),
            r#"properties/text/type: ["string","null"] is not one of"#,
        ),
        (
            closed(json!({"options": {"type": "array"}})),
            r#"properties/options: "items" is a required property"#,
        ),
        (
            closed(json!({"to": {"type": "object", "properties": {"x": {"type": "integer"}}}})),
            r#"properties/to: "additionalProperties" is a required property"#,
        ),
        (
            closed(json!({"at": {"type": "object", "format": "point", "properties": {}}})),
            "properties/at: Additional properties are not allowed ('properties'",
        ),
        (
            closed(json!({"at": {"type": "string", "format": "point"}})),
            "properties/at: Additional properties are not allowed ('format'",
        ),
        (
            closed(json!({"way": {"type": "string", "enum": []}})),
            "properties/way/enum: [] has less than 1 item",
        ),
    ];
    let cases = schemas
        .into_iter()
        .map(|(schema, rule)| (vec![definition("act", schema)], "`act`", rule))
        .collect();

    assert_each_unusable(&app, cases).await;
}

#[laravel::test]
async fn a_valid_run_is_refused_while_no_recovery_graph_is_enabled(app: Application) {
    let ending = hand_over(&app, &support::payload()).await;

    assert_refused(&ending, "NO_AGENT_GRAPH", 1011, &["No Recovery graph"]);
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_run_whose_robot_defines_no_recovery_action_is_refused_before_the_recovery_graph_is_checked(
    app: Application,
) {
    let payload = with(|payload| payload["recovery_actions"] = json!([]));

    let ending = hand_over(&app, &payload).await;

    assert_refused(
        &ending,
        "INVALID_RECOVERY_PAYLOAD",
        1003,
        &["no Recovery action"],
    );
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_run_is_refused_while_the_recovery_graph_is_disabled(app: Application) {
    support::make_graph("UI Recovery", false, true).await;
    support::make_graph("Experiments", true, false).await;

    let ending = hand_over(&app, &support::payload()).await;

    assert_refused(&ending, "NO_AGENT_GRAPH", 1011, &["No Recovery graph"]);
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_run_missing_a_field_that_may_be_null_is_refused(app: Application) {
    support::make_recovery_graph().await;
    let payload = with(|payload| {
        payload["errored_act"]
            .as_object_mut()
            .unwrap()
            .remove("input");
    });

    let ending = hand_over(&app, &payload).await;

    assert_refused(
        &ending,
        "INVALID_RECOVERY_PAYLOAD",
        1003,
        &["errored_act", "missing field `input`"],
    );
}
