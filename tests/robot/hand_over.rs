use app::testing::use_model;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::MockModel;

use crate::support;

#[laravel::test]
async fn an_accepted_run_is_recorded_as_its_robot_handed_it_over(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    use_model(&app, MockModel::from_turns(["The Pay button is gone."]));
    let backend = support::serve(&app).await;

    let ending = backend
        .open(&key)
        .await
        .hand_over(&support::payload())
        .await;

    let recovery = db::query!(
        "SELECT to_jsonb(r) - 'id' - 'robot_key_id' - 'created_at' - 'updated_at' AS columns, \
         r.id::text AS id, k.name AS robot_key \
         FROM recoveries r JOIN robot_keys k ON k.id = r.robot_key_id"
    )
    .select_one()
    .await?
    .expect("one Recovery");
    let columns: Value = recovery.try_get("columns")?;
    let id: String = recovery.try_get("id")?;
    let robot_key: String = recovery.try_get("robot_key")?;
    assert_eq!(robot_key, "invoices");
    assert_eq!(
        columns,
        json!({
            "process_name": "Pay supplier invoices",
            "platform": "Playwright",
            "os": "Linux",
            "variables": {"invoice": "INV-7", "attempts": 2},
            "ui_log": [{
                "case_id": "17",
                "activity_id": "pay",
                "activity_name": "Pay",
                "event_id": "e-1",
                "event_name": "Open invoice",
                "task_id": "open_invoice",
                "action_type": "click",
                "application": "Billing",
                "input": null,
                "ui_element_target": "#open",
                "ui_group": null,
                "timestamp": "2026-12-23T09:15:00+00:00",
                "previous_state": null,
                "current_state": "invoice open"
            }],
            "errored_case_id": "17",
            "errored_activity_id": "pay",
            "errored_activity_name": "Pay",
            "errored_event_id": "e-2",
            "errored_event_name": "Press Pay",
            "errored_task_id": "press_pay",
            "errored_action_type": "click",
            "errored_application": "Billing",
            "errored_input": null,
            "errored_error_code": "ELEMENT_NOT_FOUND",
            "errored_error_description": "No element matches #pay",
            "process_model": "<definitions/>",
            "recovery_actions": support::payload()["recovery_actions"],
            "recovery_task": "Press Pay in its new menu",
            "claimed_success": false,
            "ended_by_robot": null,
            "run_outcome": "unknown"
        })
    );
    assert_eq!(ending.close_code, 1000);
    assert_eq!(
        ending.message,
        json!({
            "type": "done",
            "id": id,
            "content": {
                "success": false,
                "process_finished": false,
                "continue_from_task_id": null,
                "loop_iteration": [],
                "variables": {"invoice": "INV-7", "attempts": 2}
            }
        })
    );
    Ok(())
}

#[laravel::test]
async fn a_run_without_a_recovery_task_is_accepted(app: Application) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    use_model(&app, MockModel::from_turns(["The Pay button is gone."]));
    let mut payload = support::payload();
    payload.as_object_mut().unwrap().remove("recovery_task");

    let ending = support::serve(&app)
        .await
        .open(&key)
        .await
        .hand_over(&payload)
        .await;

    assert_eq!(ending.message["type"], "done");
    let recovery_task = db::query!("SELECT recovery_task FROM recoveries")
        .scalar::<Option<String>>()
        .await?;
    assert_eq!(recovery_task, Some(None));
    Ok(())
}

#[laravel::test]
async fn recovery_actions_using_every_shape_the_contract_allows_are_accepted(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    support::make_recovery_graph().await;
    use_model(&app, MockModel::from_turns(["The Pay button is gone."]));
    let mut payload = support::payload();
    payload["recovery_actions"] = json!([
        {"name": "a".repeat(64), "description": "Longest name.", "input_schema": {
            "type": "object", "additionalProperties": false
        }},
        {"name": "fill-form_2", "description": "Fills a form.", "input_schema": {
            "type": "object",
            "description": "The form's fields",
            "properties": {
                "rows": {"type": "array", "items": {"type": "object", "properties": {
                    "label": {"type": "string"},
                    "at": {"type": "object", "format": "point"}
                }, "additionalProperties": false}},
                "times": {"type": "integer", "description": "How often"},
                "zoom": {"type": "number", "enum": [1, 1.5]},
                "submit": {"type": "boolean"}
            },
            "required": ["rows", "submit"],
            "additionalProperties": false
        }}
    ]);

    let ending = support::serve(&app)
        .await
        .open(&key)
        .await
        .hand_over(&payload)
        .await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
}
