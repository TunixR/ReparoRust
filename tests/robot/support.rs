use std::net::SocketAddr;

use futures_util::{SinkExt, StreamExt};
use laravel::testing::prelude::*;
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub struct Backend {
    address: SocketAddr,
}

pub async fn serve(app: &Application) -> Backend {
    app.boot().await.expect("the application boots");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("the port's address");
    let router = app.clone().into_router();
    laravel::task::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("the backend serves");
    });
    Backend { address }
}

pub enum HandOver {
    Opened(Box<Robot>),
    Refused(u16),
}

impl Backend {
    pub async fn connect(&self, robot_key: Option<&str>) -> HandOver {
        let mut request = format!("ws://{}/recovery/robot_exception/ws", self.address)
            .into_client_request()
            .expect("a WebSocket request");
        if let Some(key) = robot_key {
            request
                .headers_mut()
                .insert("X-ROBOT-KEY", key.parse().expect("a header value"));
        }
        match tokio_tungstenite::connect_async(request).await {
            Ok((socket, _)) => HandOver::Opened(Box::new(Robot { socket })),
            Err(Error::Http(response)) => HandOver::Refused(response.status().as_u16()),
            Err(error) => panic!("the handshake failed: {error}"),
        }
    }

    pub async fn open(&self, robot_key: &str) -> Robot {
        match self.connect(Some(robot_key)).await {
            HandOver::Opened(robot) => *robot,
            HandOver::Refused(status) => panic!("the backend refused the Robot with {status}"),
        }
    }
}

pub struct Robot {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

pub struct Ending {
    pub message: Value,
    pub close_code: u16,
}

impl Robot {
    pub async fn send(&mut self, message: Message) {
        self.socket.send(message).await.expect("the frame is sent");
    }

    pub async fn hand_over(mut self, payload: &Value) -> Ending {
        self.send(Message::text(payload.to_string())).await;
        self.ending().await
    }

    pub async fn ending(mut self) -> Ending {
        let message = match self.socket.next().await {
            Some(Ok(Message::Text(text))) => {
                serde_json::from_str(text.as_str()).expect("the backend sends JSON")
            }
            other => panic!("expected the backend's last message, got {other:?}"),
        };
        let close_code = match self.socket.next().await {
            Some(Ok(Message::Close(Some(frame)))) => u16::from(frame.code),
            other => panic!("expected a close frame, got {other:?}"),
        };
        Ending {
            message,
            close_code,
        }
    }
}

pub async fn add_robot_key(app: &Application, name: &str) -> String {
    let added = app
        .command_args(["robot-key:add", name, "The Robot of the invoices Process"])
        .await;
    added.assert_successful();
    added.output().trim().to_owned()
}

pub fn payload() -> Value {
    serde_json::json!({
        "contract_version": 4,
        "process_name": "Pay supplier invoices",
        "platform": "Playwright",
        "os": "Linux",
        "variables": {"invoice": "INV-7", "attempts": 2},
        "ui_log": [{
            "case_id": 17,
            "activity_id": "pay",
            "activity_name": "Pay",
            "event_id": "e-1",
            "event_name": "Open invoice",
            "task_id": "open_invoice",
            "action_type": "click",
            "application": "Billing",
            "input": null,
            "ui_element_target": "#open",
            "ui_group": null,
            "timestamp": "2026-12-23T09:15:00+00:00",
            "previous_state": null,
            "current_state": "invoice open"
        }],
        "errored_act": {
            "case_id": 17,
            "activity_id": "pay",
            "activity_name": "Pay",
            "event_id": "e-2",
            "event_name": "Press Pay",
            "task_id": "press_pay",
            "action_type": "click",
            "application": "Billing",
            "input": null,
            "error_code": "ELEMENT_NOT_FOUND",
            "error_description": "No element matches #pay"
        },
        "model": "<definitions/>",
        "recovery_actions": [{
            "name": "click",
            "description": "Click a point of the screen.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "point": {"type": "object", "format": "point", "description": "Where to click"},
                    "button": {"type": "string", "enum": ["left", "right"]}
                },
                "required": ["point"],
                "additionalProperties": false
            }
        }],
        "recovery_task": "Press Pay in its new menu"
    })
}

pub async fn make_recovery_graph() {
    make_graph("UI Recovery", true, true).await;
}

pub async fn make_graph(name: &str, enabled: bool, is_recovery_graph: bool) {
    laravel::db::query!(
        "INSERT INTO graphs (id, name, description, enabled, is_recovery_graph) \
         VALUES (uuidv7(), {name}, 'Recovers UI failures', {enabled}, {is_recovery_graph})"
    )
    .statement()
    .await
    .expect("the graph is stored");
}

pub async fn recoveries() -> i64 {
    laravel::db::query!("SELECT count(*) FROM recoveries")
        .scalar::<i64>()
        .await
        .expect("the recoveries are counted")
        .expect("a count")
}
