use std::time::Duration;

use app::testing::use_model;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use strands::types::{ContentBlock, ToolUseBlock};
use tokio_tungstenite::tungstenite::Message;

use crate::provider::Provider;
use crate::support::{self, Backend, Robot};

const PROMPT: &str = "Repair the UI. {{coordinates}}";

#[laravel::test]
async fn an_agent_acts_on_the_ui_until_it_is_finished(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([
        click("click-1", 500, 500),
        support::finish(true, "Pressed Pay."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), screenshot()).await;
    let action = robot.perform(None).await;
    robot
        .show(None, Some(("image/jpeg", support::jpeg(1280, 720))))
        .await;
    let ending = robot.ending().await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    assert_eq!(
        action,
        json!({"action_type": "click", "action_inputs": {"point": {"x": 640, "y": 360}}})
    );
    let first = support::last_message(&model, 0);
    assert_eq!(
        first[0]["text"],
        "Repair the UI. Give each point in a 1000x1000 space: x from 0 to 1000 (left to right), \
         y from 0 to 1000 (top to bottom).\ntask: Press Pay"
    );
    assert_eq!(first[1]["text"], "a form");
    assert_eq!(first[2]["image"]["format"], "png");
    let second = support::last_message(&model, 1);
    let shown = second[0]["toolResult"]["content"].as_array().unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["image"]["format"], "jpeg");
    assert_eq!(
        latest_report().await?,
        json!({
            "goal_reached": true,
            "summary": "Pressed Pay.",
            "actions": [{"name": "click", "worked": true}]
        })
    );
    let requests = model.requests();
    let sent = serde_json::to_string(&requests[1].messages)?;
    assert_eq!(sent.matches("Press Pay").count(), 1, "{sent}");
    let tools: Vec<_> = requests[0].tool_specs.iter().collect();
    let names: Vec<_> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, ["click", "finished"]);
    assert_eq!(tools[0].description, "Click a point of the screen.");
    let schema = tools[0].input_schema.as_ref().unwrap();
    assert_eq!(
        schema["properties"]["point"],
        json!({
            "type": "object",
            "description": "Where to click",
            "properties": {"x": {"type": "integer"}, "y": {"type": "integer"}},
            "required": ["x", "y"],
            "additionalProperties": false
        })
    );
    Ok(())
}

#[laravel::test]
async fn a_point_reaches_the_robot_in_the_pixels_of_the_latest_image(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let cases = [
        ("normalized_1000", (1280, 720), (1000, 1000), (1279, 719)),
        ("normalized_1000", (1366, 768), (333, 0), (454, 0)),
        ("screenshot_pixels", (1280, 720), (640, 359), (640, 359)),
        ("qwen2_5_resized", (1920, 1080), (966, 546), (960, 540)),
        ("qwen2_5_resized", (100, 100), (140, 280), (50, 99)),
        ("qwen2_5_resized", (4000, 4000), (1792, 3584), (2000, 3999)),
    ];
    for (space, (width, height), (x, y), (pixel_x, pixel_y)) in cases {
        db::query!("UPDATE models SET coordinate_space = {space}")
            .statement()
            .await?;
        let model = MockModel::from_turns([click("click-1", x, y), support::finish(true, "Done.")]);
        let mut robot = ui.hand_over(&model).await;
        let image = support::png(width, height);

        robot.show(None, Some(("image/png", image))).await;
        let action = robot.perform(None).await;
        robot.show(Some("a menu"), None).await;

        assert_eq!(
            action["action_inputs"]["point"],
            json!({"x": pixel_x, "y": pixel_y}),
            "{space} {width}x{height}"
        );
        assert_eq!(robot.ending().await.message["type"], "done");
    }
    Ok(())
}

#[laravel::test]
async fn points_nested_in_an_actions_inputs_are_converted_too(app: Application) {
    let ui = Ui::set_up(&app).await;
    let inputs = json!({"path": [{"x": 0, "y": 0}, {"x": 500, "y": 500}], "to": {"at": {"x": 100, "y": 200}}});
    let model = MockModel::from_turns([
        support::call("drag", "drag-1", inputs),
        support::finish(true, "Done."),
    ]);
    let mut payload = support::payload();
    let point = json!({"type": "object", "format": "point"});
    payload["recovery_actions"] = json!([{
        "name": "drag",
        "description": "Drag along a path.",
        "input_schema": {
            "type": "object",
            "properties": {
                "path": {"type": "array", "items": point},
                "to": {"type": "object", "properties": {"at": point}, "additionalProperties": false}
            },
            "additionalProperties": false
        }
    }]);
    let mut robot = ui.hand_over_with(&model, &payload).await;

    robot
        .show(None, Some(("image/png", support::png(200, 100))))
        .await;
    let action = robot.perform(None).await;
    robot.show(Some("a menu"), None).await;

    assert_eq!(
        action["action_inputs"],
        json!({"path": [{"x": 0, "y": 0}, {"x": 100, "y": 50}], "to": {"at": {"x": 20, "y": 20}}})
    );
    assert_eq!(robot.ending().await.message["type"], "done");
}

#[laravel::test]
async fn a_call_that_cant_be_performed_reaches_no_robot_and_the_model_is_told_why(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let point = json!({"x": 1, "y": 1});
    let two_calls = MockTurn::content(vec![
        ContentBlock::ToolUse(ToolUseBlock::new("click", "a", json!({"point": point}))),
        ContentBlock::ToolUse(ToolUseBlock::new(
            "finished",
            "b",
            json!({"goal_reached": true, "summary": "Clicked."}),
        )),
    ]);
    let cases = [
        (
            support::call("teleport", "a", json!({})),
            "'teleport' not found",
        ),
        (
            support::call("click", "a", json!({"button": "left"})),
            "\"point\" is a required property",
        ),
        (
            support::call("click", "a", json!({"point": point, "button": "middle"})),
            "button: \"middle\" is not one of",
        ),
        (
            click("a", 1001, 5),
            "the point (1001, 5) is outside the 1000x1000 space",
        ),
        (click("a", 5, -1), "the point (5, -1) is outside"),
        (
            support::call("finished", "a", json!({"summary": "Done."})),
            "\"goal_reached\" is a required property",
        ),
        (two_calls, "call one tool per turn"),
    ];
    for (call, reason) in cases {
        let model = MockModel::from_turns([call, support::finish(false, "Gave up.")]);
        let mut robot = ui.hand_over(&model).await;

        robot.show(None, screenshot()).await;

        assert_eq!(robot.ending().await.message["type"], "done");
        let told = refusal(&model, 1);
        assert!(told.contains(reason), "{told}");
        assert_eq!(latest_report().await?["summary"], "Gave up.");
    }
    let performed = db::query!("SELECT count(*) FROM performed_actions")
        .scalar::<i64>()
        .await?;
    assert_eq!(performed, Some(0));
    Ok(())
}

#[laravel::test]
async fn a_ui_without_an_image_has_no_coordinates_to_point_at(app: Application) {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 1, 1), support::finish(false, "Gave up.")]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), None).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(
        support::last_message(&model, 0),
        json!([{"text": "Repair the UI. \ntask: Press Pay"}, {"text": "a form"}])
    );
    let told = refusal(&model, 1);
    assert!(told.contains("the latest Observation has none"), "{told}");
}

#[laravel::test]
async fn an_action_is_on_record_before_it_is_sent_and_with_its_answer_after(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([
        click("a", 500, 500),
        click("b", 250, 250),
        support::finish(false, "Pay stays disabled."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), screenshot()).await;
    let first = robot.receive().await;
    let recorded_before = actions_on_record().await?;
    robot.answer(&first, None).await;
    robot
        .show(Some("a menu"), Some(("image/png", support::png(640, 360))))
        .await;
    robot.perform(Some("Pay is disabled")).await;
    let ending = robot.ending().await;

    assert_eq!(ending.message["type"], "done", "{}", ending.message);
    let mut on_form = json!({
        "name": "click", "worked": null, "observation_text": "a form", "ended": false,
        "model_inputs": {"point": {"x": 500, "y": 500}},
        "robot_inputs": {"point": {"x": 640, "y": 360}}
    });
    assert_eq!(recorded_before, json!([on_form]));
    on_form["worked"] = json!(true);
    on_form["ended"] = json!(true);
    let on_menu = json!({
        "name": "click", "worked": false, "observation_text": "a menu", "ended": true,
        "model_inputs": {"point": {"x": 250, "y": 250}},
        "robot_inputs": {"point": {"x": 160, "y": 90}}
    });
    assert_eq!(actions_on_record().await?, json!([on_form, on_menu]));
    assert_eq!(refusal(&model, 2), "Error: Pay is disabled");
    assert_eq!(
        latest_report().await?["actions"],
        json!([{"name": "click", "worked": true}, {"name": "click", "worked": false}])
    );
    Ok(())
}

#[laravel::test]
async fn a_frame_nobody_asked_for_is_dropped(app: Application) {
    let ui = Ui::set_up(&app).await;
    let mut provider = Provider::serve_every_model().await;
    let mut robot = ui.hand_over_payload(&support::payload()).await;

    robot.show(None, screenshot()).await;
    let (_, answer) = provider.request().await;
    robot.send(Message::text("{\"success\": false}")).await;
    robot.send(Message::binary(vec![1, 2, 3])).await;
    robot.pong().await;
    answer.call("click", &json!({"point": {"x": 500, "y": 500}}));
    robot.perform(None).await;
    robot.show(Some("a menu"), None).await;
    let (request, answer) = provider.request().await;
    answer.text("Done.");

    assert_eq!(robot.ending().await.message["type"], "done");
    let messages = request.body["messages"].as_array().unwrap();
    assert_eq!(messages.last().unwrap()["content"], "a menu");
}

#[laravel::test]
async fn an_answer_of_the_wrong_kind_leaves_the_action_unknown_and_the_model_is_told(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 500, 500), support::finish(false, "Gave up.")]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    robot.receive().await;
    robot.send(Message::binary(support::png(1, 1))).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let told = refusal(&model, 1);
    assert!(
        told.contains("a binary frame where JSON was expected"),
        "{told}"
    );
    let actions = &latest_report().await?["actions"];
    assert_eq!(*actions, json!([{"name": "click", "worked": null}]));
    Ok(())
}

#[laravel::test]
async fn an_action_that_worked_is_never_told_as_failed_when_the_ui_cant_be_shown(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let announced = json!({"text": null, "image": {"media_type": "image/jpeg"}}).to_string();
    let cases = [
        (
            Message::binary(support::png(1280, 720)),
            "announced as Jpeg and is Png",
        ),
        (Message::binary(vec![0; 8]), "its image can't be read"),
        (Message::text("{}"), "no binary frame followed"),
    ];
    for (image, reason) in cases {
        let model = MockModel::from_turns([
            click("a", 500, 500),
            click("b", 500, 500),
            support::finish(false, "Gave up."),
        ]);
        let mut robot = ui.hand_over(&model).await;

        robot.show(None, screenshot()).await;
        robot.perform(None).await;
        robot.receive().await;
        robot.send(Message::text(announced.clone())).await;
        robot.send(image).await;

        assert_eq!(robot.ending().await.message["type"], "done");
        let result = &support::last_message(&model, 1)[0]["toolResult"];
        assert_eq!(result["status"], "success", "{reason}");
        let told = result["content"][0]["text"].as_str().unwrap();
        assert!(told.starts_with("`click` worked"), "{told}");
        assert!(told.contains(reason), "{told}");
        assert!(refusal(&model, 2).contains("the latest Observation has none"));
        let actions = &latest_report().await?["actions"];
        assert_eq!(*actions, json!([{"name": "click", "worked": true}]));
    }
    Ok(())
}

#[laravel::test]
async fn a_first_observation_that_shows_nothing_fails_the_recovery(app: Application) {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns(["Unasked."]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some(" "), None).await;

    assert_eq!(robot.ending().await.message["code"], "INTERNAL_ERROR");
    assert_eq!(model.requests().len(), 0);
}

#[laravel::test]
async fn an_agent_that_stops_without_finishing_did_not_reach_its_goal(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns(["It looks repaired."]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), None).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(
        latest_report().await?,
        json!({
            "goal_reached": false,
            "summary": "Stopped without calling `finished`.",
            "actions": []
        })
    );
    Ok(())
}

#[laravel::test]
async fn a_robot_lost_during_an_action_fails_the_run_and_leaves_the_action_unknown(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([click("a", 500, 500)]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    robot.receive().await;
    drop(robot);

    let ended = async {
        loop {
            let failure =
                db::query!("SELECT failure_reason FROM graph_runs WHERE status = 'failed'")
                    .scalar::<String>()
                    .await?;
            if failure.is_some() {
                return Ok::<_, laravel::Error>(failure);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let failure = laravel::task::timeout(Duration::from_secs(10), ended).await;
    assert_eq!(
        failure.expect("the run ends")?.as_deref(),
        Some("The connection to the Robot was lost")
    );
    assert_eq!(actions_on_record().await?[0]["worked"], json!(null));
    assert_eq!(model.requests().len(), 1);
    Ok(())
}

#[laravel::test]
async fn an_agent_that_reasons_sees_the_ui_first_when_it_needs_images(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    db::query!("UPDATE agents SET type = 'reasons', needs_images = true")
        .statement()
        .await?;
    let model = MockModel::from_turns(["The Pay button is gone."]);
    let mut robot = ui.hand_over(&model).await;

    robot
        .show(
            Some("a form"),
            Some(("image/jpeg", support::jpeg(1280, 720))),
        )
        .await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let first = support::last_message(&model, 0);
    assert_eq!(first[1]["text"], "a form");
    assert_eq!(first[2]["image"]["format"], "jpeg");
    Ok(())
}

#[laravel::test]
async fn only_an_agent_that_acts_asks_its_model_for_one_call_per_reply(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let mut provider = Provider::serve_every_model().await;

    let mut robot = ui.hand_over_payload(&support::payload()).await;
    robot.show(Some("a form"), None).await;
    let (acting, answer) = provider.request().await;
    answer.text("Nothing to repair.");
    robot.ending().await;
    db::query!("UPDATE agents SET type = 'reasons'")
        .statement()
        .await?;
    let robot = ui.hand_over_payload(&support::payload()).await;
    let (reasoning, answer) = provider.request().await;
    answer.text("Nothing to repair.");
    robot.ending().await;

    assert_eq!(acting.body["parallel_tool_calls"], false);
    assert_eq!(acting.body["tools"][0]["function"]["name"], "click");
    assert_eq!(reasoning.body.get("parallel_tool_calls"), None);
    Ok(())
}

struct Ui<'a> {
    app: &'a Application,
    backend: Backend,
    key: String,
}

impl<'a> Ui<'a> {
    async fn set_up(app: &'a Application) -> Self {
        let key = support::add_robot_key(app, "invoices").await;
        support::make_acting_graph(PROMPT).await;
        let backend = support::serve(app).await;
        Self { app, backend, key }
    }

    async fn hand_over(&self, model: &MockModel) -> Robot {
        self.hand_over_with(model, &support::payload()).await
    }

    async fn hand_over_with(&self, model: &MockModel, payload: &Value) -> Robot {
        use_model(self.app, model.clone());
        self.hand_over_payload(payload).await
    }

    async fn hand_over_payload(&self, payload: &Value) -> Robot {
        let mut robot = self.backend.open(&self.key).await;
        robot.send(Message::text(payload.to_string())).await;
        robot
    }
}

fn screenshot() -> Option<(&'static str, Vec<u8>)> {
    Some(("image/png", support::png(1280, 720)))
}

fn click(id: &str, x: i64, y: i64) -> MockTurn {
    support::call("click", id, json!({"point": {"x": x, "y": y}}))
}

fn refusal(model: &MockModel, request: usize) -> String {
    let message = support::last_message(model, request);
    let result = &message[0]["toolResult"];
    assert_eq!(result["status"], "error", "{message}");
    let content = result["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{message}");
    content[0]["text"].as_str().expect("text").to_owned()
}

async fn latest_report() -> laravel::Result<Value> {
    let report = db::query!("SELECT output FROM agent_runs ORDER BY started_at DESC LIMIT 1")
        .scalar::<Value>()
        .await?;
    Ok(report.expect("a report"))
}

async fn actions_on_record() -> laravel::Result<Value> {
    let actions = db::query!(
        "SELECT jsonb_agg(jsonb_build_object( \
             'name', name, 'worked', worked, 'observation_text', observation_text, \
             'model_inputs', model_inputs, 'robot_inputs', robot_inputs, \
             'ended', ended_at IS NOT NULL) ORDER BY started_at) FROM performed_actions"
    )
    .scalar::<Value>()
    .await?;
    Ok(actions.expect("performed actions"))
}
