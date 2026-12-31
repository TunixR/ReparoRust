use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::response::Response;
use laravel::routing::Router;
use laravel::task;
use tokio::select;
use tokio::sync::oneshot;

use super::answer::Answer;
use super::ending;
use super::hand_over::{self, HandedOver, Refusal};
use super::panics::caught;
use super::socket::{RobotGone, RobotSocket};
use crate::auth::robot_keys::Robot;
use crate::models::RobotKey;
use crate::server::ServerShutdown;

pub fn routes(route: &mut Router) {
    route.get("/recovery/robot_exception/ws", connect);
}

async fn connect(Robot(robot_key): Robot, upgrade: WebSocketUpgrade) -> laravel::Result<Response> {
    let (opened, opening) = oneshot::channel();
    task::background(async move {
        if let Ok(socket) = opening.await {
            serve(RobotSocket::new(socket), &robot_key).await;
        }
        Ok(())
    })?;
    Ok(upgrade.on_upgrade(async move |socket| {
        let _ = opened.send(socket);
    }))
}

async fn serve(mut socket: RobotSocket, robot_key: &RobotKey) {
    let told = caught(recover(&mut socket, robot_key)).await;
    match told.flatten() {
        Ok(Ok(answer)) => socket.end(answer).await,
        Ok(Err(gone)) => socket.leave(gone).await,
        Err(error) => socket.end(Refusal::internal(error).into()).await,
    }
}

async fn recover(
    socket: &mut RobotSocket,
    robot_key: &RobotKey,
) -> laravel::Result<Result<Answer, RobotGone>> {
    let server = laravel::resolve::<ServerShutdown>().await?;
    let taken = select! {
        biased;
        taken = take(socket, robot_key) => taken,
        () = server.begun() => Ok(Err(Refusal::ServerShutdown)),
    };
    match taken {
        Ok(Ok(handed_over)) => ending::reach(handed_over, socket, &server).await,
        Ok(Err(refusal)) => Ok(Ok(refusal.into())),
        Err(gone) => Ok(Err(gone)),
    }
}

async fn take(
    socket: &mut RobotSocket,
    robot_key: &RobotKey,
) -> Result<Result<HandedOver, Refusal>, RobotGone> {
    Ok(match socket.receive().await? {
        Message::Text(text) => hand_over::take(robot_key, text.as_str()).await,
        _ => Err(Refusal::InvalidPayload(
            "The Recovery payload must be JSON in a text frame".into(),
        )),
    })
}
