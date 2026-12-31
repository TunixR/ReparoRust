use std::fmt;
use std::pin::pin;

use axum::extract::ws::{Message, WebSocket};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::select;
use tokio::sync::{mpsc, oneshot};

use crate::gui_agent::observation::{Image, MediaType, Observation};

#[derive(Clone)]
pub struct RobotHandle {
    requests: mpsc::Sender<Request>,
}

pub struct Requests(mpsc::Receiver<Request>);

#[derive(Debug)]
pub enum RequestError {
    WrongAnswer(String),
    RobotLost,
}

pub struct Performed {
    pub worked: bool,
    pub error: Option<String>,
}

type Answer<T> = oneshot::Sender<Result<T, RequestError>>;

enum Request {
    Observe(Answer<Observation>),
    Perform(Value, Answer<Performed>),
}

pub fn handle() -> (RobotHandle, Requests) {
    let (requests, received) = mpsc::channel(1);
    (RobotHandle { requests }, Requests(received))
}

impl RobotHandle {
    pub(super) async fn observe(&self) -> Result<Observation, RequestError> {
        self.ask(Request::Observe).await
    }

    pub async fn perform(&self, name: &str, inputs: &Value) -> Result<Performed, RequestError> {
        let content = json!({"action_type": name, "action_inputs": inputs});
        self.ask(|answer| Request::Perform(content, answer)).await
    }

    async fn ask<T>(&self, request: impl FnOnce(Answer<T>) -> Request) -> Result<T, RequestError> {
        let (answer, answered) = oneshot::channel();
        self.requests
            .send(request(answer))
            .await
            .map_err(|_| RequestError::RobotLost)?;
        answered.await.map_err(|_| RequestError::RobotLost)?
    }
}

pub async fn serve_while<T>(
    socket: &mut WebSocket,
    requests: Requests,
    work: impl Future<Output = T>,
) -> T {
    let mut work = pin!(work);
    select! {
        done = &mut work => return done,
        () = answer_requests(socket, requests) => {}
    }
    work.await
}

pub async fn next_frame(socket: &mut WebSocket) -> Option<Message> {
    loop {
        match socket.recv().await? {
            Ok(Message::Ping(_) | Message::Pong(_)) => {}
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(frame) => return Some(frame),
        }
    }
}

async fn answer_requests(socket: &mut WebSocket, Requests(mut requests): Requests) {
    loop {
        let request = select! {
            biased;
            frame = next_frame(socket) => {
                if frame.is_none() {
                    return;
                }
                tracing::warn!("The Robot sent a frame nobody asked for, so it was dropped");
                continue;
            }
            Some(request) = requests.recv() => request,
        };
        let lost = match request {
            Request::Observe(answer) => reply(answer, observe(socket).await),
            Request::Perform(content, answer) => reply(answer, perform(socket, content).await),
        };
        if lost {
            return;
        }
    }
}

fn reply<T>(answer: Answer<T>, answered: Result<T, RequestError>) -> bool {
    let lost = matches!(answered, Err(RequestError::RobotLost));
    let _ = answer.send(answered);
    lost
}

async fn observe(socket: &mut WebSocket) -> Result<Observation, RequestError> {
    #[derive(Deserialize)]
    struct Shown {
        text: Option<String>,
        image: Option<Announced>,
    }
    #[derive(Deserialize)]
    struct Announced {
        media_type: MediaType,
    }

    let asked = json!({"type": "observe", "content": {}});
    let shown: Shown = exchange(socket, &asked).await?;
    let text = shown.text.filter(|text| !text.trim().is_empty());
    let image = match shown.image {
        Some(Announced { media_type }) => {
            let Message::Binary(bytes) = answer_of(socket).await? else {
                return Err(wrong("no binary frame followed the image it announced"));
            };
            let image = Image::read(media_type, bytes.into());
            Some(image.map_err(|error| wrong(format!("its image can't be read: {error}")))?)
        }
        None => None,
    };
    if text.is_none() && image.is_none() {
        return Err(wrong("its Observation has neither a text nor an image"));
    }
    Ok(Observation { text, image })
}

async fn perform(socket: &mut WebSocket, content: Value) -> Result<Performed, RequestError> {
    #[derive(Deserialize)]
    struct Answered {
        success: Value,
        #[serde(default)]
        error: Value,
    }

    let asked = json!({"type": "action", "content": content});
    let answered: Answered = exchange(socket, &asked).await?;
    let error = match answered.error {
        Value::Null => None,
        Value::String(error) => Some(error),
        error => Some(error.to_string()),
    };
    Ok(Performed {
        worked: answered.success == true,
        error,
    })
}

async fn exchange<T: for<'de> Deserialize<'de>>(
    socket: &mut WebSocket,
    asked: &Value,
) -> Result<T, RequestError> {
    socket
        .send(Message::text(asked.to_string()))
        .await
        .map_err(|_| RequestError::RobotLost)?;
    let Message::Text(text) = answer_of(socket).await? else {
        return Err(wrong("it sent a binary frame where JSON was expected"));
    };
    serde_json::from_str(text.as_str()).map_err(|error| wrong(error.to_string()))
}

async fn answer_of(socket: &mut WebSocket) -> Result<Message, RequestError> {
    next_frame(socket).await.ok_or(RequestError::RobotLost)
}

fn wrong(reason: impl Into<String>) -> RequestError {
    RequestError::WrongAnswer(reason.into())
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongAnswer(reason) => write!(f, "The Robot's answer can't be used: {reason}"),
            Self::RobotLost => f.write_str("The connection to the Robot was lost"),
        }
    }
}

impl std::error::Error for RequestError {}
