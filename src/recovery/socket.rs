use std::fmt;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use serde::Deserialize;
use serde_json::Value;
use tokio::select;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, sleep_until, timeout_at};

use super::answer::{Answer, NORMAL_CLOSURE};

const PING_EVERY: Duration = Duration::from_secs(10);
pub const LONGEST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_CODE: usize = 255;
const LONGEST_DESCRIPTION: usize = 4096;

pub struct RobotSocket {
    socket: WebSocket,
    last_heard: Instant,
    pings: Interval,
}

#[derive(Debug)]
pub enum RobotGone {
    Aborted(String),
    Disconnected,
    Silent,
    ObserveUnanswered,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Unasked {
    Abort {
        #[serde(default)]
        error_code: Value,
        #[serde(default)]
        error_description: Value,
    },
}

impl RobotSocket {
    pub fn new(socket: WebSocket) -> Self {
        let mut pings = interval_at(Instant::now() + PING_EVERY, PING_EVERY);
        pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self {
            socket,
            last_heard: Instant::now(),
            pings,
        }
    }

    pub async fn receive(&mut self) -> Result<Message, RobotGone> {
        loop {
            let heard = select! {
                biased;
                heard = self.socket.recv() => heard,
                () = sleep_until(self.last_heard + LONGEST_WAIT) => {
                    return Err(RobotGone::Silent);
                }
                _ = self.pings.tick() => {
                    self.send_frame(Message::Ping(Bytes::new())).await?;
                    continue;
                }
            };
            self.last_heard = Instant::now();
            match heard {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(RobotGone::Disconnected),
                Some(Ok(frame)) => {
                    return match reason_to_abort(&frame) {
                        Some(reason) => Err(RobotGone::Aborted(reason)),
                        None => Ok(frame),
                    };
                }
            }
        }
    }

    pub async fn send(&mut self, message: &Value) -> Result<(), RobotGone> {
        self.send_frame(Message::text(message.to_string())).await
    }

    async fn send_frame(&mut self, frame: Message) -> Result<(), RobotGone> {
        timeout_at(self.last_heard + LONGEST_WAIT, self.socket.send(frame))
            .await
            .map_err(|_| RobotGone::Silent)?
            .map_err(|_| RobotGone::Disconnected)
    }

    pub async fn end(mut self, answer: Answer) {
        if self.send(&answer.message).await.is_ok() {
            self.close(answer.close_code, answer.close_reason).await;
        }
    }

    pub async fn leave(self, gone: RobotGone) {
        if let RobotGone::Aborted(_) = gone {
            self.close(NORMAL_CLOSURE, "").await;
        }
    }

    async fn close(mut self, code: u16, reason: &'static str) {
        let frame = CloseFrame {
            code,
            reason: reason.into(),
        };
        let _ = self.send_frame(Message::Close(Some(frame))).await;
    }
}

fn reason_to_abort(frame: &Message) -> Option<String> {
    let Message::Text(text) = frame else {
        return None;
    };
    let Unasked::Abort {
        error_code,
        error_description,
    } = serde_json::from_str(text.as_str()).ok()?;
    let given: Vec<_> = [
        (error_code, LONGEST_CODE),
        (error_description, LONGEST_DESCRIPTION),
    ]
    .into_iter()
    .filter_map(|(value, longest)| Some(storable(&as_text(value)?, longest)))
    .collect();
    Some(if given.is_empty() {
        "The Robot gave no reason".into()
    } else {
        given.join(": ")
    })
}

fn storable(text: &str, longest: usize) -> String {
    let kept = text.chars().filter(|character| *character != '\0');
    kept.take(longest).collect()
}

pub fn as_text(value: Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text),
        value => Some(value.to_string()),
    }
}

impl fmt::Display for RobotGone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Aborted(reason) => write!(f, "The Robot ended the Recovery: {reason}"),
            Self::Disconnected => f.write_str("The connection to the Robot was lost"),
            Self::Silent => write!(
                f,
                "The Robot sent nothing for {} seconds",
                LONGEST_WAIT.as_secs()
            ),
            Self::ObserveUnanswered => write!(
                f,
                "The Robot left `observe` unanswered for {} seconds",
                LONGEST_WAIT.as_secs()
            ),
        }
    }
}
