use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::ContextWindowOverflowError;
use strands::testing::{MockModel, MockTurn};

use crate::support;
use crate::ui::{Ui, click, latest_report, screenshot, two_clicks};

#[laravel::test]
async fn an_agent_stops_once_forty_of_its_actions_were_performed(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns((1..=50).map(|n| click(&format!("click-{n}"), n, n)));
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    for action in 1..=41 {
        if action == 3 {
            robot.perform(Some("Pay is disabled")).await;
        } else {
            robot.perform(None).await;
            robot.show(Some("a form"), screenshot()).await;
        }
    }

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(model.requests().len(), 41);
    let report = latest_report().await?;
    assert_eq!(report["goal_reached"], false);
    assert_eq!(
        report["summary"],
        "Stopped without calling `finished`: 40 Recovery actions were performed."
    );
    assert_eq!(report["actions"].as_array().unwrap().len(), 41);
    Ok(())
}

#[laravel::test]
async fn an_agent_stops_once_five_of_its_actions_in_a_row_fail(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns((1..=20).map(|n| click(&format!("click-{n}"), n, n)));
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    for action in 1..=10 {
        if action == 5 {
            robot.perform(None).await;
            robot.show(None, screenshot()).await;
        } else {
            robot.perform(Some("Pay is disabled")).await;
        }
    }

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(
        latest_report().await?["summary"],
        "Stopped without calling `finished`: 5 Recovery actions in a row failed."
    );
    Ok(())
}

#[laravel::test]
async fn an_agent_stops_once_three_replies_in_a_row_cant_be_used(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let model = MockModel::from_turns([
        MockTurn::text("It looks repaired."),
        support::call("teleport", "teleport-1", json!({})),
        click("click-1", 500, 500),
        two_clicks(),
        support::call("click", "click-2", json!({"button": "left"})),
        support::call("wait", "wait-1", json!({"seconds": 31})),
        support::finish(true, "Never asked for."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    robot.perform(None).await;
    robot.show(None, screenshot()).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(model.requests().len(), 6);
    let told = support::last_message(&model, 1);
    assert_eq!(
        told,
        json!([{"text": "Nothing was performed: every reply must call one tool. Call `finished` \
                         if the work on the UI is over."}])
    );
    assert_eq!(
        latest_report().await?,
        json!({
            "goal_reached": false,
            "summary": "Stopped without calling `finished`: 3 replies in a row could not be used.",
            "actions": [{"name": "click", "worked": true}]
        })
    );
    Ok(())
}

#[laravel::test]
async fn a_reply_that_can_be_used_starts_the_count_of_unusable_ones_again(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let text = || MockTurn::text("It looks repaired.");
    let model = MockModel::from_turns([
        text(),
        text(),
        click("click-1", 500, 500),
        text(),
        text(),
        support::call("wait", "wait-1", json!({"seconds": 0})),
        text(),
        text(),
        support::finish(false, "Pay stays disabled."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    robot.perform(Some("Pay is disabled")).await;
    robot.show(None, screenshot()).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(latest_report().await?["summary"], "Pay stays disabled.");
    Ok(())
}

#[laravel::test]
async fn an_agent_told_to_go_on_after_a_long_run_still_has_its_whole_conversation(
    app: Application,
) {
    let ui = Ui::set_up(&app).await;
    let clicks = (1..=25).map(|n| click(&format!("click-{n}"), n, n));
    let model = MockModel::from_turns(clicks.chain([
        MockTurn::text("It looks repaired."),
        support::finish(true, "Repaired."),
    ]));
    let mut robot = ui.hand_over(&model).await;

    robot.show(None, screenshot()).await;
    for _ in 1..=25 {
        robot.perform(None).await;
        robot.show(None, screenshot()).await;
    }

    assert_eq!(robot.ending().await.message["type"], "done");
    let messages = &model.requests()[26].messages;
    assert_eq!(messages.len(), 53);
    assert!(messages[0].text().contains("task: Press Pay"));
    let sent = serde_json::to_string(messages).unwrap();
    assert_eq!(sent.matches(r#""image":"#).count(), 5);
}

#[laravel::test]
async fn a_conversation_too_long_for_its_model_is_shortened_and_stays_whole_on_record(
    app: Application,
) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    let too_long =
        || MockTurn::error(|| ContextWindowOverflowError::new("context_length_exceeded").into());
    let model = MockModel::from_turns([
        click("click-1", 1, 1),
        click("click-2", 2, 2),
        click("click-3", 3, 3),
        too_long(),
        too_long(),
        too_long(),
        too_long(),
        support::finish(true, "Repaired."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    let long_text = "a long form ".repeat(500);
    robot.show(Some("a form"), screenshot()).await;
    for _ in 1..=3 {
        robot.perform(None).await;
        robot.show(Some(&long_text), screenshot()).await;
    }

    assert_eq!(robot.ending().await.message["type"], "done");
    let requests = model.requests();
    let sent = &requests[7].messages;
    assert_eq!((requests[3].messages.len(), sent.len()), (7, 3));
    assert!(sent[0].text().contains("task: Press Pay"));
    assert!(serde_json::to_string(&sent[2])?.contains(&long_text));
    let whole = format!("%{long_text}%");
    let kept = laravel::db::query!(
        "SELECT jsonb_build_array(count(*), count(*) FILTER (WHERE content::text LIKE {whole})) \
         FROM messages"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(kept, Some(json!([9, 3])));
    Ok(())
}

#[laravel::test]
async fn only_the_newest_images_stay_in_the_conversation(app: Application) -> laravel::Result<()> {
    let ui = Ui::set_up(&app).await;
    laravel::db::query!("UPDATE models SET max_images = 2")
        .statement()
        .await?;
    let model = MockModel::from_turns([
        click("click-1", 1, 1),
        click("click-2", 2, 2),
        support::finish(true, "Repaired."),
    ]);
    let mut robot = ui.hand_over(&model).await;

    robot.show(Some("a form"), screenshot()).await;
    robot.perform(None).await;
    robot.show(None, screenshot()).await;
    robot.perform(None).await;
    robot.show(None, screenshot()).await;

    assert_eq!(robot.ending().await.message["type"], "done");
    let requests = model.requests();
    let images = |request: usize| -> Value {
        let sent = serde_json::to_value(&requests[request].messages).unwrap();
        json!([
            sent[0]["content"][2].get("image").is_some(),
            sent.pointer("/2/content/0/toolResult/content/0/image")
                .is_some(),
            sent.pointer("/4/content/0/toolResult/content/0/image")
                .is_some(),
        ])
    };
    assert_eq!(images(1), json!([true, true, false]));
    assert_eq!(images(2), json!([false, true, true]));
    let first = serde_json::to_value(&requests[2].messages[0].content)?;
    assert_eq!(first[1], json!({"text": "a form"}));
    assert_eq!(
        first[2],
        json!({"text": "An older image was here, and was dropped."})
    );
    let kept = laravel::db::query!(
        "SELECT count(*) FROM messages WHERE jsonb_path_exists(content, '$.**.image')"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(kept, Some(3));
    Ok(())
}
