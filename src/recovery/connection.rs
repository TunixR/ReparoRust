use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use laravel::context::Context;
use laravel::routing::Router;
use laravel::task;

use super::answer::Answer;
use super::ending;
use super::hand_over::{self, Refusal};
use crate::auth::robot_keys::Robot;
use crate::models::{Graph, Recovery, RobotKey};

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
    match taken {
        Ok((recovery, graph)) => {
            if let Err(error) = task::background(recover(socket, recovery, graph)) {
                laravel::report(error);
            }
        }
        Err(refusal) => end(socket, refusal.into()).await,
    }
}

async fn recover(socket: WebSocket, recovery: Recovery, graph: Graph) -> laravel::Result<()> {
    let answer = ending::reach(&graph, recovery)
        .await
        .unwrap_or_else(|error| Refusal::internal(error).into());
    end(socket, answer).await;
    Ok(())
}

async fn end(mut socket: WebSocket, answer: Answer) {
    if socket
        .send(Message::text(answer.message.to_string()))
        .await
        .is_ok()
    {
        let frame = CloseFrame {
            code: answer.close_code,
            reason: answer.close_reason.into(),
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
