use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use laravel::context::Context;
use laravel::routing::Router;
use serde_json::{Value, json};

use super::hand_over::{self, Refusal};
use crate::auth::robot_keys::Robot;
use crate::models::{Recovery, RobotKey};

const NORMAL_CLOSURE: u16 = 1000;
const UNSUPPORTED_DATA: u16 = 1003;
const INTERNAL_ERROR: u16 = 1011;

pub fn routes(route: &mut Router) {
    route.get("/recovery/robot_exception/ws", connect);
}

async fn connect(Robot(robot_key): Robot, upgrade: WebSocketUpgrade) -> Response {
    let context = Context::current().expect("a route runs in Laravel's context");
    upgrade.on_upgrade(move |socket| context.scope(serve(socket, robot_key)))
}

async fn serve(mut socket: WebSocket, robot_key: RobotKey) {
    let Some(first) = first_frame(&mut socket).await else {
        return;
    };
    let taken = match first {
        Message::Text(text) => hand_over::take(&robot_key, text.as_str()).await,
        _ => Err(Refusal::InvalidPayload(
            "The Recovery payload must be JSON in a text frame".into(),
        )),
    };
    let (message, close_code, reason) = match taken {
        Ok(recovery) => (done(&recovery), NORMAL_CLOSURE, ""),
        Err(refusal) => {
            let (code, content, close_code) = error(refusal);
            (
                json!({"type": "error", "code": code, "content": content}),
                close_code,
                code,
            )
        }
    };
    if socket
        .send(Message::text(message.to_string()))
        .await
        .is_ok()
    {
        let frame = CloseFrame {
            code: close_code,
            reason: reason.into(),
        };
        let _ = socket.send(Message::Close(Some(frame))).await;
    }
}

async fn first_frame(socket: &mut WebSocket) -> Option<Message> {
    loop {
        match socket.recv().await? {
            Ok(Message::Ping(_) | Message::Pong(_)) => {}
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(frame) => return Some(frame),
        }
    }
}

fn done(recovery: &Recovery) -> Value {
    json!({
        "type": "done",
        "id": recovery.id,
        "content": {
            "success": false,
            "process_finished": false,
            "continue_from_task_id": null,
            "loop_iteration": [],
            "variables": recovery.variables.0,
        }
    })
}

fn error(refusal: Refusal) -> (&'static str, String, u16) {
    match refusal {
        Refusal::UnsupportedContractVersion(content) => {
            ("UNSUPPORTED_CONTRACT_VERSION", content, UNSUPPORTED_DATA)
        }
        Refusal::InvalidPayload(content) => ("INVALID_RECOVERY_PAYLOAD", content, UNSUPPORTED_DATA),
        Refusal::NoRecoveryGraph => (
            "NO_AGENT_GRAPH",
            "No Recovery graph is enabled, so Reparo can't recover the run".into(),
            INTERNAL_ERROR,
        ),
        Refusal::Internal => (
            "INTERNAL_ERROR",
            "Reparo failed to take the run".into(),
            INTERNAL_ERROR,
        ),
    }
}
