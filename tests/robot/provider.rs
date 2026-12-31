use std::net::SocketAddr;

use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use laravel::db;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::support;

pub struct Provider {
    requests: mpsc::UnboundedReceiver<(Request, Answer)>,
}

#[derive(Debug)]
pub struct Request {
    pub authorization: String,
    pub connection: SocketAddr,
    pub body: Value,
}

#[derive(Debug)]
pub struct Answer(oneshot::Sender<(Value, &'static str)>);

impl Provider {
    pub async fn serve_every_model() -> Self {
        let (sender, requests) = mpsc::unbounded_channel();
        let router = Router::new()
            .route("/v1/chat/completions", post(complete))
            .with_state(sender);
        let address = support::listen(router).await;
        let address = format!("http://{address}/v1");
        db::query!("UPDATE models SET address = {address}")
            .statement()
            .await
            .expect("the Models have the provider's address");
        Self { requests }
    }

    pub async fn request(&mut self) -> (Request, Answer) {
        support::soon(self.requests.recv())
            .await
            .expect("a request")
    }
}

impl Answer {
    pub async fn no_longer_awaited(mut self) {
        support::soon(self.0.closed()).await;
    }

    pub fn text(self, text: &str) {
        self.send(json!({"role": "assistant", "content": text}), "stop");
    }

    pub fn report(self, outputs: &Value) {
        self.call("strands_structured_output", outputs);
    }

    pub fn call(self, tool: &str, inputs: &Value) {
        let call = json!({
            "index": 0,
            "id": "call-1",
            "type": "function",
            "function": {"name": tool, "arguments": inputs.to_string()}
        });
        self.send(
            json!({"role": "assistant", "tool_calls": [call]}),
            "tool_calls",
        );
    }

    fn send(self, delta: Value, finish_reason: &'static str) {
        self.0
            .send((delta, finish_reason))
            .expect("the backend waits for the answer");
    }
}

async fn complete(
    State(requests): State<mpsc::UnboundedSender<(Request, Answer)>>,
    ConnectInfo(connection): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let (answer, answered) = oneshot::channel();
    let request = Request {
        authorization: headers[AUTHORIZATION].to_str().expect("text").to_owned(),
        connection,
        body,
    };
    requests
        .send((request, Answer(answer)))
        .expect("the test listens");
    let (delta, finish_reason) = answered.await.expect("the test answers");
    let chunk = |delta: Value, finish_reason: Option<&str>| {
        let choice = json!({"index": 0, "delta": delta, "finish_reason": finish_reason});
        json!({
            "id": "completion-1",
            "object": "chat.completion.chunk",
            "created": 0,
            "model": "small-text",
            "choices": [choice]
        })
    };
    let events = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        chunk(delta, None),
        chunk(json!({}), Some(finish_reason))
    );
    ([(CONTENT_TYPE, "text/event-stream")], events)
}
