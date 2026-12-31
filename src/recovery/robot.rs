use std::fmt;
use std::pin::pin;
use std::time::Duration;

use axum::extract::ws::Message;
use laravel::{Error, task};
use serde::Deserialize;
use serde_json::{Value, json};
use strands::{CancelHandle, CancelOptions, CancelSignal};
use tokio::select;
use tokio::sync::{mpsc, oneshot};

use super::socket::{LONGEST_WAIT, RobotGone, RobotSocket, as_text};
use crate::gui_agent::observation::{Image, MediaType, Observation};

const LAST_MOMENTS: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct RobotHandle {
    requests: mpsc::Sender<Request>,
    cancelled: CancelSignal,
}

pub struct Requests {
    received: mpsc::Receiver<Request>,
    cancel: CancelHandle,
}

#[derive(Debug)]
pub enum RequestError {
    WrongAnswer(String),
    Unanswered,
}

enum NoAnswer {
    Wrong(String),
    Gone(RobotGone),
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
    let cancel = CancelHandle::new();
    let cancelled = cancel.signal();
    (
        RobotHandle {
            requests,
            cancelled,
        },
        Requests { received, cancel },
    )
}

impl RobotHandle {
    pub(super) async fn observe(&self) -> Result<Observation, RequestError> {
        self.ask(Request::Observe).await
    }

    pub async fn perform(&self, name: &str, inputs: &Value) -> Result<Performed, RequestError> {
        let content = json!({"action_type": name, "action_inputs": inputs});
        self.ask(|answer| Request::Perform(content, answer)).await
    }

    pub fn cancel_signal(&self) -> CancelSignal {
        self.cancelled.clone()
    }

    pub fn still_wanted(&self) -> laravel::Result<()> {
        if self.cancelled.is_cancelled() {
            let reason = self.cancelled.reason();
            return Err(Error::msg(reason.expect("a cancel has a reason")));
        }
        Ok(())
    }

    pub async fn until_cancelled<T>(
        &self,
        work: impl Future<Output = laravel::Result<T>>,
    ) -> laravel::Result<T> {
        let last_moments = async {
            self.cancelled.cancelled().await;
            task::sleep(LAST_MOMENTS).await;
        };
        let done = select! {
            done = work => Some(done),
            () = last_moments => None,
        };
        self.still_wanted()?;
        done.expect("only cancelled work is dropped")
    }

    async fn ask<T>(&self, request: impl FnOnce(Answer<T>) -> Request) -> Result<T, RequestError> {
        let (answer, answered) = oneshot::channel();
        self.requests
            .send(request(answer))
            .await
            .map_err(|_| RequestError::Unanswered)?;
        answered.await.map_err(|_| RequestError::Unanswered)?
    }
}

pub async fn serve_while<T>(
    socket: &mut RobotSocket,
    Requests { received, cancel }: Requests,
    work: impl Future<Output = T>,
) -> Result<T, RobotGone> {
    let mut work = pin!(work);
    let gone = select! {
        biased;
        gone = answer_requests(socket, received) => gone,
        done = &mut work => return Ok(done),
    };
    cancel.cancel(CancelOptions::builder().message(gone.to_string()).build());
    work.await;
    Err(gone)
}

async fn answer_requests(
    socket: &mut RobotSocket,
    mut requests: mpsc::Receiver<Request>,
) -> RobotGone {
    loop {
        let request = select! {
            biased;
            frame = socket.receive() => match frame {
                Ok(_) => {
                    tracing::warn!("The Robot sent a frame nobody asked for, so it was dropped");
                    continue;
                }
                Err(gone) => return gone,
            },
            Some(request) = requests.recv() => request,
        };
        let replied = match request {
            Request::Observe(answer) => {
                let shown = task::timeout(LONGEST_WAIT, observe(socket)).await;
                let shown = shown.unwrap_or(Err(NoAnswer::Gone(RobotGone::ObserveUnanswered)));
                reply(answer, shown)
            }
            Request::Perform(content, answer) => reply(answer, perform(socket, content).await),
        };
        if let Err(gone) = replied {
            return gone;
        }
    }
}

fn reply<T>(answer: Answer<T>, answered: Result<T, NoAnswer>) -> Result<(), RobotGone> {
    let told = match answered {
        Ok(answered) => Ok(answered),
        Err(NoAnswer::Wrong(reason)) => Err(RequestError::WrongAnswer(reason)),
        Err(NoAnswer::Gone(gone)) => return Err(gone),
    };
    let _ = answer.send(told);
    Ok(())
}

async fn observe(socket: &mut RobotSocket) -> Result<Observation, NoAnswer> {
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
            let Message::Binary(bytes) = socket.receive().await? else {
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

async fn perform(socket: &mut RobotSocket, content: Value) -> Result<Performed, NoAnswer> {
    #[derive(Deserialize)]
    struct Answered {
        success: Value,
        #[serde(default)]
        error: Value,
    }

    let asked = json!({"type": "action", "content": content});
    let answered: Answered = exchange(socket, &asked).await?;
    Ok(Performed {
        worked: answered.success == true,
        error: as_text(answered.error),
    })
}

async fn exchange<T: for<'de> Deserialize<'de>>(
    socket: &mut RobotSocket,
    asked: &Value,
) -> Result<T, NoAnswer> {
    socket.send(asked).await?;
    let Message::Text(text) = socket.receive().await? else {
        return Err(wrong("it sent a binary frame where JSON was expected"));
    };
    serde_json::from_str(text.as_str()).map_err(|error| wrong(error.to_string()))
}

fn wrong(reason: impl Into<String>) -> NoAnswer {
    NoAnswer::Wrong(reason.into())
}

impl From<RobotGone> for NoAnswer {
    fn from(gone: RobotGone) -> Self {
        Self::Gone(gone)
    }
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongAnswer(reason) => write!(f, "The Robot's answer can't be used: {reason}"),
            Self::Unanswered => f.write_str("The Robot is gone"),
        }
    }
}

impl std::error::Error for RequestError {}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::time::Instant;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn cancelled_work_has_five_seconds_to_end() {
        let (robot, requests) = handle();
        let reason = CancelOptions::builder().message("Enough").build();
        requests.cancel.cancel(reason);
        let cancelled = Instant::now();
        let mut ended_by_itself = false;
        let slow = async {
            task::sleep(Duration::from_millis(4900)).await;
            ended_by_itself = true;
            Ok(())
        };

        let slow = robot.until_cancelled(slow).await;
        assert!(ended_by_itself);
        assert_eq!(slow.unwrap_err().to_string(), "Enough");
        assert!(cancelled.elapsed() < LAST_MOMENTS);

        let endless = robot
            .until_cancelled(pending::<laravel::Result<()>>())
            .await;
        assert_eq!(endless.unwrap_err().to_string(), "Enough");
        assert_eq!(cancelled.elapsed().as_secs(), 9);
    }
}
