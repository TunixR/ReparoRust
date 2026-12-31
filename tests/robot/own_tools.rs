use std::pin::pin;
use std::time::Duration;

use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};

use crate::support;
use crate::ui::{Ui, click, latest_report, refusal, screenshot};

#[laravel::test]
async fn a_wait_over_thirty_seconds_is_refused_and_one_of_thirty_goes_ahead(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([
        support::call("wait", "wait-1", json!({"seconds": 31})),
        support::call("wait", "wait-2", json!({"seconds": 30})),
        support::finish(true, "The form loaded."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a spinner"), None).await;
    while calls_on_record().await?.as_array().map_or(0, Vec::len) < 2 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let waited = seconds_until(robot.show(Some("a form"), None)).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    assert!((29..40).contains(&waited), "{waited}");
    let refused = refusal(&model, 1);
    assert_eq!(refused, "seconds: 31 is greater than the maximum of 30");
    let shown = &support::last_message(&model, 2)[0]["toolResult"]["content"];
    assert_eq!(*shown, json!([{"text": "a form"}]));
    assert_eq!(latest_report().await?["actions"], json!([]));
    Ok(())
}

async fn seconds_until(shown: impl Future<Output = ()>) -> u64 {
    let mut shown = pin!(shown);
    let mut seconds = 0;
    loop {
        tokio::select! {
            biased;
            () = &mut shown => return seconds,
            () = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(1)).await;
        tokio::time::resume();
        seconds += 1;
    }
}

#[laravel::test]
async fn a_changed_variable_keeps_its_type_and_goes_back_to_the_robot(app: Application) {
    let ui = Ui::set_up(&app).await;
    let cases = [
        (json!(1000), json!(700), Some(json!(700))),
        (json!(1000), json!("700"), Some(json!(700))),
        (json!(1000), json!("seven hundred"), None),
        (json!(1000), json!(700.5), None),
        (json!(1000), json!(700.0), None),
        (json!(1000), json!(true), None),
        (json!(1000.5), json!(700), Some(json!(700.0))),
        (json!(false), json!("true"), Some(json!(true))),
        (json!(true), json!(1), None),
        (json!([1]), json!("[1, 2]"), Some(json!([1, 2]))),
        (json!([1]), json!({"a": 1}), None),
        (json!({"a": 1}), json!({"a": 2}), Some(json!({"a": 2}))),
        (json!("1000"), json!("700"), Some(json!("700"))),
        (json!("1000"), json!(700), None),
        (json!(null), json!([7]), Some(json!([7]))),
    ];
    for (held, given, stored) in cases {
        let model = MockModel::from_turns([
            support::call(
                "alter_variable",
                "alter-1",
                json!({"name": "budget", "value": given}),
            ),
            support::finish(true, "Changed it."),
        ]);
        let mut payload = support::payload();
        payload["variables"] = json!({"budget": held, "invoice": "INV-7"});
        let mut robot = ui.hand_over_with(&model, &payload).await;

        robot.show(Some("a form"), None).await;
        let ending = robot.ending().await;

        let case = format!("{held} changed to {given}");
        let result = &support::last_message(&model, 1)[0]["toolResult"];
        let status = if stored.is_some() { "success" } else { "error" };
        assert_eq!(result["status"], status, "{case}: {result}");
        let expected = json!({"budget": stored.unwrap_or(held), "invoice": "INV-7"});
        assert_eq!(ending.message["content"]["variables"], expected, "{case}");
    }
}

#[laravel::test]
async fn a_variable_the_recovery_doesnt_have_is_refused_with_the_ones_it_has(app: Application) {
    let ui = Ui::set_up(&app).await;
    let inputs = json!({"name": "budget", "value": 1});
    let model = MockModel::from_turns([
        support::call("alter_variable", "alter-1", inputs),
        support::finish(false, "Gave up."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), None).await;
    let ending = robot.ending().await;

    assert_eq!(
        ending.message["content"]["variables"],
        support::payload()["variables"]
    );
    assert_eq!(
        refusal(&model, 1),
        "Error: the Recovery has no Variable `budget`. It has: `invoice`, `attempts`"
    );
}

#[laravel::test]
async fn the_next_agent_gets_the_variables_as_they_were_left(app: Application) {
    let ui = Ui::set_up(&app).await;
    let variables = json!({"variables": {"type": "object"}});
    support::add_step("check", variables, json!({}), None).await;
    support::add_transition("infer", "check", 1, None).await;
    let inputs = json!({"name": "attempts", "value": 3});
    let model = MockModel::from_turns([
        support::call("alter_variable", "alter-1", inputs),
        support::finish(true, "Counted."),
        MockTurn::text("Three attempts."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), None).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let prompt = &support::last_message(&model, 2)[0]["text"];
    assert_eq!(
        *prompt,
        "Do check.\nvariables: {\"invoice\":\"INV-7\",\"attempts\":3}"
    );
}

#[laravel::test]
async fn an_agents_own_outputs_are_arguments_of_finished(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let outputs = json!({
        "type": "object",
        "properties": {
            "invoice_total": {"type": "number", "description": "The total on the screen"},
            "due": {"type": ["string", "null"]},
            "note": {"type": "string"}
        },
        "required": ["invoice_total", "due"]
    });
    db::query!("UPDATE agents SET outputs = {outputs}")
        .statement()
        .await?;
    let done =
        json!({"goal_reached": true, "summary": "Read it.", "invoice_total": 12.5, "due": null});
    let model = MockModel::from_turns([
        support::finish(true, "Read it."),
        support::call("finished", "finished-2", done),
    ]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(Some("a form"), None).await;
    robot.ending().await;

    let refused = refusal(&model, 1);
    assert_eq!(
        refused,
        "\"invoice_total\" is a required property; \"due\" is a required property"
    );
    assert_eq!(
        latest_report().await?,
        json!({
            "goal_reached": true, "summary": "Read it.", "invoice_total": 12.5, "due": null,
            "note": null,
            "actions": []
        })
    );
    let model = MockModel::from_turns(["Done.", "Done.", "Done."]);
    let mut robot = ui.hand_over(&model).await;
    robot.show(Some("a form"), None).await;
    robot.ending().await;

    let report = latest_report().await?;
    assert_eq!(report["goal_reached"], false);
    assert_eq!(report.get("invoice_total"), Some(&json!(null)));
    assert_eq!(report.get("note"), Some(&json!(null)));
    Ok(())
}

#[laravel::test]
async fn the_backends_own_tools_are_on_record_and_the_robots_actions_are_not_among_them(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([
        support::call("wait", "wait-1", json!({"seconds": 0})),
        click("click-1", 500, 500),
        support::call(
            "alter_variable",
            "alter-1",
            json!({"name": "attempts", "value": "none"}),
        ),
        support::finish(true, "Pressed Pay."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    robot.show(None, screenshot()).await;
    robot.perform(None).await;
    robot.show(Some("a menu"), None).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(
        calls_on_record().await?,
        json!([
            {"name": "wait", "inputs": {"seconds": 0}, "succeeded": true},
            {
                "name": "alter_variable",
                "inputs": {"name": "attempts", "value": "none"},
                "succeeded": false
            },
            {
                "name": "finished",
                "inputs": {"goal_reached": true, "summary": "Pressed Pay."},
                "succeeded": true
            }
        ])
    );
    Ok(())
}

#[laravel::test]
async fn a_model_that_wants_observation_tags_gets_them_around_what_it_led_to(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    db::query!("UPDATE models SET observation_tags = true")
        .statement()
        .await?;
    let model = MockModel::from_turns([
        click("click-1", 500, 500),
        support::finish(true, "Pressed Pay."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), screenshot()).await;
    robot.perform(None).await;
    robot.show(Some("a menu"), screenshot()).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let first = support::last_message(&model, 0);
    assert_eq!(first.as_array().unwrap().len(), 3, "{first}");
    let shown = support::last_message(&model, 1);
    let shown = shown[0]["toolResult"]["content"].as_array().unwrap();
    assert_eq!(shown.len(), 4);
    assert_eq!(shown[0]["text"], "<observation>");
    assert_eq!(shown[1]["text"], "a menu");
    assert_eq!(shown[2]["image"]["format"], "png");
    assert_eq!(shown[3]["text"], "</observation>");
    Ok(())
}

async fn calls_on_record() -> laravel::Result<Value> {
    let calls = db::query!(
        "SELECT coalesce(jsonb_agg(jsonb_build_object( \
             'name', name, 'inputs', inputs, 'succeeded', succeeded) ORDER BY started_at), '[]') \
         FROM tool_calls"
    )
    .scalar::<Value>()
    .await?;
    Ok(calls.expect("tool calls"))
}
