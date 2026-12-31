use app::testing::use_model;
use laravel::db;
use laravel::storage::{self, FakeDisk};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use strands::types::{ContentBlock, ToolUseBlock};
use tokio_tungstenite::tungstenite::Message;

use crate::support::{self, Backend, Robot};

const PROMPT: &str = "Repair the UI. {{coordinates}}";

pub struct Ui<'a> {
    app: &'a Application,
    backend: Backend,
    key: String,
    pub storage: FakeDisk,
}

impl<'a> Ui<'a> {
    pub async fn set_up(app: &'a Application) -> Self {
        let storage = storage::fake("s3").expect("no disk was used yet");
        let key = support::add_robot_key(app, "invoices").await;
        support::make_acting_graph(PROMPT).await;
        let backend = support::serve(app).await;
        Self {
            app,
            backend,
            key,
            storage,
        }
    }

    pub async fn hand_over(&self, model: &MockModel) -> Robot {
        self.hand_over_with(model, &support::payload()).await
    }

    pub async fn hand_over_with(&self, model: &MockModel, payload: &Value) -> Robot {
        use_model(self.app, model.clone());
        self.hand_over_payload(payload).await
    }

    pub async fn hand_over_payload(&self, payload: &Value) -> Robot {
        let mut robot = self.backend.open(&self.key).await;
        robot.send(Message::text(payload.to_string())).await;
        robot
    }
}

pub fn screenshot() -> Option<(&'static str, Vec<u8>)> {
    Some(("image/png", support::png(1280, 720)))
}

pub fn click(id: &str, x: i64, y: i64) -> MockTurn {
    support::call("click", id, json!({"point": {"x": x, "y": y}}))
}

pub fn two_clicks() -> MockTurn {
    let inputs = json!({"point": {"x": 1, "y": 1}});
    MockTurn::content(
        ["a", "b"].map(|id| ContentBlock::ToolUse(ToolUseBlock::new("click", id, inputs.clone()))),
    )
}

pub fn refusal(model: &MockModel, request: usize) -> String {
    let message = support::last_message(model, request);
    let result = &message[0]["toolResult"];
    assert_eq!(result["status"], "error", "{message}");
    let content = result["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{message}");
    content[0]["text"].as_str().expect("text").to_owned()
}

pub async fn latest_report() -> laravel::Result<Value> {
    let report = db::query!("SELECT output FROM agent_runs ORDER BY started_at DESC LIMIT 1")
        .scalar::<Value>()
        .await?;
    Ok(report.expect("a report"))
}
