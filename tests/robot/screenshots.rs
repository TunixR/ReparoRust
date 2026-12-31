use laravel::db;
use laravel::stream::TryStreamExt;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::MockModel;

use crate::provider::Provider;
use crate::support;
use crate::ui::{Ui, click, screenshot};

#[laravel::test]
async fn a_screenshot_is_stored_before_the_model_sees_it(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut provider = Provider::serve_every_model().await;
    let mut robot = ui.hand_over_payload(&support::payload()).await;

    robot.show(None, screenshot()).await;
    let (request, answer) = provider.request().await;
    let stored: Vec<String> = ui.storage.all_files("").try_collect().await?;
    answer.call(
        "finished",
        &json!({"goal_reached": true, "summary": "Nothing to repair."}),
    );
    robot.ending().await;

    let recovery = db::query!("SELECT id::text FROM recoveries")
        .scalar::<String>()
        .await?
        .expect("a Recovery");
    let [key] = stored.as_slice() else {
        panic!("expected one screenshot, got {stored:?}");
    };
    assert!(key.starts_with(&format!("recoveries/{recovery}/")), "{key}");
    assert!(key.ends_with(".png"), "{key}");
    ui.storage
        .assert_contents(key, support::png(1280, 720))
        .await;
    let sent = request.body.to_string();
    assert!(sent.contains("data:image/png;base64,"), "{sent}");
    Ok(())
}

#[laravel::test]
async fn a_message_and_the_action_chosen_from_it_point_to_the_same_screenshot(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([
        click("a", 500, 500),
        click("b", 250, 250),
        support::finish(true, "Pressed Pay."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), screenshot()).await;
    robot.perform(None).await;
    robot.show(None, screenshot()).await;
    robot.perform(None).await;
    let last = support::jpeg(1280, 720);
    robot.show(None, Some(("image/jpeg", last.clone()))).await;
    let ending = robot.ending().await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let shown = screenshots_in_messages().await?;
    let keys: Vec<_> = shown.iter().map(stored_key).collect();
    let [first, second, third] = keys.as_slice() else {
        panic!("expected three screenshots, got {shown:?}");
    };
    assert_ne!(first, second);
    assert!(third.ends_with(".jpg"), "{third}");
    ui.storage
        .assert_contents(first, support::png(1280, 720))
        .await;
    ui.storage
        .assert_contents(second, support::png(1280, 720))
        .await;
    ui.storage.assert_contents(third, last).await;
    assert_eq!(screenshots_of_actions().await?, json!(shown[..2]));
    let opening = db::query!("SELECT content FROM messages WHERE position = 0")
        .scalar::<Value>()
        .await?
        .expect("the first message");
    assert_eq!(opening[1], json!({"text": "a form"}));
    assert_eq!(
        opening[2],
        json!({"image": {"format": "png", "screenshot": {"stored": first}}})
    );
    Ok(())
}

#[laravel::test]
async fn an_agent_that_reasons_sees_the_ui_first_and_its_screenshot_is_on_record(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    db::query!("UPDATE agents SET type = 'reasons', needs_images = true")
        .statement()
        .await?;
    let model = MockModel::from_turns(["The Pay button is gone."]);
    let mut robot = ui.hand_over(&model).await;
    let image = support::jpeg(1280, 720);

    robot
        .show(Some("a form"), Some(("image/jpeg", image.clone())))
        .await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let first = support::last_message(&model, 0);
    assert_eq!(first[1]["text"], "a form");
    assert_eq!(first[2]["image"]["format"], "jpeg");
    let shown = screenshots_in_messages().await?;
    assert_eq!(shown.len(), 1);
    ui.storage
        .assert_contents(&stored_key(&shown[0]), image)
        .await;
    Ok(())
}

#[laravel::test]
async fn a_recovery_goes_on_when_storage_fails_and_its_screenshots_are_marked_missing(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    ui.storage.put("recoveries", "in the way").await?;
    let model =
        MockModel::from_turns([click("a", 500, 500), support::finish(true, "Pressed Pay.")]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    robot.perform(None).await;
    robot.show(None, screenshot()).await;
    let ending = robot.ending().await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let first = support::last_message(&model, 0);
    assert_eq!(first[1]["image"]["format"], "png");
    assert_eq!(screenshots_in_messages().await?, ["missing", "missing"]);
    assert_eq!(screenshots_of_actions().await?, json!(["missing"]));
    let worked = db::query!("SELECT worked FROM performed_actions")
        .scalar::<bool>()
        .await?;
    assert_eq!(worked, Some(true));
    Ok(())
}

#[laravel::test]
async fn a_wait_is_on_record_with_the_screenshot_it_led_to(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([
        support::call("wait", "wait-1", json!({"seconds": 0})),
        support::finish(false, "Nothing changed."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), None).await;
    robot.show(None, screenshot()).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let shown = screenshots_in_messages().await?;
    let output = db::query!("SELECT output FROM tool_calls WHERE name = 'wait'")
        .scalar::<String>()
        .await?
        .expect("the wait's output");
    assert_eq!(
        serde_json::from_str::<Value>(&output)?,
        json!({"image": {"format": "png", "screenshot": {"stored": stored_key(&shown[0])}}})
    );
    Ok(())
}

#[laravel::test]
async fn an_action_chosen_from_text_has_no_screenshot(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let press = |id| support::call("press_enter", id, json!({}));
    let model =
        MockModel::from_turns([press("a"), press("b"), support::finish(true, "Confirmed.")]);
    let mut payload = support::payload();
    payload["recovery_actions"] = json!([{
        "name": "press_enter",
        "description": "Press Enter.",
        "input_schema": {"type": "object", "properties": {}, "additionalProperties": false}
    }]);
    let mut robot = ui.hand_over_with(&model, &payload).await;

    robot.show(None, screenshot()).await;
    robot.perform(None).await;
    robot.show(Some("a menu"), None).await;
    robot.perform(None).await;
    robot.show(Some("a receipt"), None).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let shown = screenshots_in_messages().await?;
    assert_eq!(
        screenshots_of_actions().await?,
        json!([{"stored": stored_key(&shown[0])}, null])
    );
    Ok(())
}

fn stored_key(screenshot: &Value) -> String {
    let key = screenshot["stored"].as_str();
    key.unwrap_or_else(|| panic!("{screenshot} is not stored"))
        .to_owned()
}

pub async fn screenshots_in_messages() -> laravel::Result<Vec<Value>> {
    let images = db::query!(
        "SELECT jsonb_agg(image -> 'screenshot' ORDER BY position) \
         FROM messages, jsonb_path_query(content, 'strict $.**.image') AS image"
    )
    .scalar::<Value>()
    .await?;
    Ok(serde_json::from_value(images.expect("images"))?)
}

async fn screenshots_of_actions() -> laravel::Result<Value> {
    let screenshots =
        db::query!("SELECT jsonb_agg(screenshot ORDER BY started_at) FROM performed_actions")
            .scalar::<Value>()
            .await?;
    Ok(screenshots.expect("performed actions"))
}
