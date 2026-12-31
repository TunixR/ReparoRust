use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use laravel::context::Context;
use laravel::routing::Router;
use laravel::task;

use super::ending;
use super::hand_over::{self, Refusal};
use super::socket::RobotSocket;
use crate::agents::recovery_graph::RecoveryGraph;
use crate::auth::robot_keys::Robot;
use crate::models::{Recovery, RobotKey};

pub fn routes(route: &mut Router) {
    route.get("/recovery/robot_exception/ws", connect);
}

async fn connect(Robot(robot_key): Robot, upgrade: WebSocketUpgrade) -> Response {
    let context = Context::current().expect("a route runs in Laravel's context");
    upgrade.on_upgrade(move |socket| context.scope(serve(socket, robot_key)))
}

async fn serve(socket: WebSocket, robot_key: RobotKey) {
    let mut socket = RobotSocket::new(socket);
    let first = match socket.receive().await {
        Ok(first) => first,
        Err(gone) => return socket.leave(gone).await,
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
        Err(refusal) => socket.end(refusal.into()).await,
    }
}

async fn recover(
    mut socket: RobotSocket,
    recovery: Recovery,
    graph: RecoveryGraph,
) -> laravel::Result<()> {
    match ending::reach(&graph, recovery, &mut socket).await {
        Ok(Ok(answer)) => socket.end(answer).await,
        Ok(Err(gone)) => socket.leave(gone).await,
        Err(error) => socket.end(Refusal::internal(error).into()).await,
    }
    Ok(())
}
