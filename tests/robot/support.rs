use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use strands::types::{ContentBlock, ToolUseBlock};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub struct Backend {
    address: SocketAddr,
}

pub async fn serve(app: &Application) -> Backend {
    app.boot().await.expect("the application boots");
    app::before_serving().await.expect("the server can start");
    let address = listen(app.clone().into_router()).await;
    Backend { address }
}

pub async fn listen(router: axum::Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("the port's address");
    laravel::task::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("the server runs");
    });
    address
}

pub async fn soon<T>(awaited: impl Future<Output = T>) -> T {
    laravel::task::timeout(Duration::from_secs(20), awaited)
        .await
        .expect("the backend is not that slow")
}

pub async fn until_requested(model: &MockModel, times: usize) {
    soon(async {
        while model.requests().len() < times {
            laravel::task::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

pub async fn pass(time: Duration) {
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

pub async fn hand_over(app: &Application, robot_key: &str, payload: &Value) -> Ending {
    let backend = serve(app).await;
    backend.open(robot_key).await.hand_over(payload).await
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

    pub async fn start(&mut self, payload: &Value) {
        self.send(Message::text(payload.to_string())).await;
    }

    pub async fn hand_over(mut self, payload: &Value) -> Ending {
        self.start(payload).await;
        self.ending().await
    }

    async fn next(&mut self) -> Option<Result<Message, Error>> {
        loop {
            match soon(self.socket.next()).await {
                Some(Ok(Message::Ping(_))) => {}
                frame => return frame,
            }
        }
    }

    pub async fn answer_ping(&mut self) {
        match soon(self.socket.next()).await {
            Some(Ok(Message::Ping(_))) => {}
            other => panic!("expected a Ping, got {other:?}"),
        }
        self.socket.flush().await.expect("the Pong is sent");
    }

    pub async fn receive(&mut self) -> Value {
        match self.next().await {
            Some(Ok(Message::Text(text))) => {
                serde_json::from_str(text.as_str()).expect("the backend sends JSON")
            }
            other => panic!("expected a message of the backend, got {other:?}"),
        }
    }

    pub async fn show(&mut self, text: Option<&str>, image: Option<(&str, Vec<u8>)>) {
        assert_eq!(
            self.receive().await,
            json!({"type": "observe", "content": {}})
        );
        let announced = image.as_ref().map(|(kind, _)| json!({"media_type": kind}));
        let shown = json!({"text": text, "image": announced});
        self.send(Message::text(shown.to_string())).await;
        if let Some((_, bytes)) = image {
            self.send(Message::binary(bytes)).await;
        }
    }

    pub async fn perform(&mut self, error: Option<&str>) -> Value {
        let request = self.receive().await;
        self.answer(&request, error).await;
        request["content"].clone()
    }

    pub async fn answer(&mut self, request: &Value, error: Option<&str>) {
        assert_eq!(request["type"], "action", "{request}");
        let answer = json!({
            "success": error.is_none(),
            "action_type": request["content"]["action_type"],
            "error": error
        });
        self.send(Message::text(answer.to_string())).await;
    }

    pub async fn pong(&mut self) {
        self.send(Message::Ping("read so far".into())).await;
        match soon(self.socket.next()).await {
            Some(Ok(Message::Pong(_))) => {}
            other => panic!("expected a Pong, got {other:?}"),
        }
    }

    pub async fn abort(&mut self, mut abort: Value) {
        abort["type"] = json!("abort");
        self.send(Message::text(abort.to_string())).await;
    }

    pub async fn closed(mut self) -> Option<u16> {
        match self.next().await {
            Some(Ok(Message::Close(Some(frame)))) => Some(u16::from(frame.code)),
            Some(Err(_)) | None => None,
            other => panic!("expected the end of the connection, got {other:?}"),
        }
    }

    pub async fn ending(mut self) -> Ending {
        Ending {
            message: self.receive().await,
            close_code: self.closed().await.expect("a close frame"),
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

pub async fn disable_robot_keys() {
    laravel::db::query!("UPDATE robot_keys SET enabled = false")
        .statement()
        .await
        .expect("the Robot keys are disabled");
}

pub fn payload() -> Value {
    json!({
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
    make_recovery_graph_of("Say what went wrong.", json!({}), None).await;
}

pub async fn make_recovery_graph_of(prompt: &str, inputs: Value, outputs: Option<Value>) {
    make_graph("UI Recovery", true, true).await;
    let inputs = json!({"type": "object", "properties": inputs});
    laravel::db::query!(
        "WITH model AS ( \
             INSERT INTO models (id, name, provider, address, updated_at) \
             VALUES (uuidv7(), 'small-text', 'vllm', 'http://127.0.0.1:9/v1', '2026-12-01') RETURNING id \
         ), agent AS ( \
             INSERT INTO agents (id, name, description, prompt, inputs, outputs, model_id) \
             SELECT uuidv7(), 'Recovery Inferer', 'Finds the failure', {prompt}, {inputs}, {outputs}, id \
             FROM model RETURNING id \
         ) \
         INSERT INTO steps (id, graph_id, agent_id, name, is_first) \
         SELECT uuidv7(), graphs.id, agent.id, 'infer', true FROM graphs, agent \
         WHERE graphs.is_recovery_graph"
    )
    .statement()
    .await
    .expect("the graph's step is stored");
}

pub async fn make_acting_graph(prompt: &str) {
    let task = json!({"task": {"type": "string", "default": "Press Pay"}});
    make_recovery_graph_of(prompt, task, None).await;
    laravel::db::query!(
        "WITH agent AS (UPDATE agents SET type = 'acts_on_ui') \
         UPDATE models SET coordinate_space = 'normalized_1000'"
    )
    .statement()
    .await
    .expect("the agent acts on the UI");
}

pub async fn add_step(name: &str, inputs: Value, input_map: Value, outputs: Option<Value>) {
    let agent = format!("{name} agent");
    let prompt = format!("Do {name}.");
    let inputs = json!({
        "type": "object",
        "properties": inputs,
        "required": inputs.as_object().expect("inputs by name").keys().collect::<Vec<_>>()
    });
    laravel::db::query!(
        "WITH agent AS ( \
             INSERT INTO agents (id, name, description, prompt, inputs, outputs, model_id) \
             SELECT uuidv7(), {agent}, 'Takes a step', {prompt}, {inputs}, {outputs}, id \
             FROM models RETURNING id \
         ) \
         INSERT INTO steps (id, graph_id, agent_id, name, input_map) \
         SELECT uuidv7(), graphs.id, agent.id, {name}, {input_map} FROM graphs, agent"
    )
    .statement()
    .await
    .expect("the step is stored");
}

pub async fn add_transition(source: &str, target: &str, priority: i32, condition: Option<Value>) {
    laravel::db::query!(
        "INSERT INTO transitions (id, source_step_id, target_step_id, priority, condition) \
         SELECT uuidv7(), source.id, target.id, {priority}, {condition} \
         FROM steps source, steps target WHERE source.name = {source} AND target.name = {target}"
    )
    .statement()
    .await
    .expect("the transition is stored");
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

pub async fn grant_tool(agent: &str, tool: &str, max_calls: i32, required: bool) {
    laravel::db::query!(
        "INSERT INTO tool_grants (id, agent_id, tool_id, max_calls, required) \
         SELECT uuidv7(), agents.id, tools.id, {max_calls}, {required} \
         FROM agents, tools WHERE agents.name = {agent} AND tools.name = {tool}"
    )
    .statement()
    .await
    .expect("the tool is granted");
}

pub async fn add_called_agent(name: &str, inputs: Value, outputs: Option<Value>, max_calls: i32) {
    let description = format!("Does the work of {name}");
    let prompt = format!("Work as {name}.");
    laravel::db::query!(
        "INSERT INTO agents (id, name, description, prompt, inputs, outputs, model_id) \
         SELECT uuidv7(), {name}, {description}, {prompt}, {inputs}, {outputs}, id FROM models"
    )
    .statement()
    .await
    .expect("the called agent is stored");
    grant_agent("Recovery Inferer", name, max_calls).await;
}

pub async fn grant_agent(caller: &str, called: &str, max_calls: i32) {
    laravel::db::query!(
        "INSERT INTO agent_grants (id, agent_id, called_agent_id, max_calls) \
         SELECT uuidv7(), caller.id, called.id, {max_calls} \
         FROM agents caller, agents called \
         WHERE caller.name = {caller} AND called.name = {called}"
    )
    .statement()
    .await
    .expect("the agent is granted");
}

pub fn call(tool: &str, id: &str, inputs: Value) -> MockTurn {
    MockTurn::content(vec![ContentBlock::ToolUse(ToolUseBlock::new(
        tool, id, inputs,
    ))])
}

pub fn finish(goal_reached: bool, summary: &str) -> MockTurn {
    let inputs = json!({"goal_reached": goal_reached, "summary": summary});
    call("finished", "finished-1", inputs)
}

pub fn last_message(model: &MockModel, request: usize) -> Value {
    let requests = model.requests();
    let message = requests[request].messages.last().expect("a message");
    serde_json::to_value(&message.content).expect("the message is JSON")
}

pub fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 2, 0, 0, 0]);
    bytes
}

pub fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = b"\xff\xd8\xff\xc0\x00\x11\x08".to_vec();
    bytes.extend(height.to_be_bytes());
    bytes.extend(width.to_be_bytes());
    bytes.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    bytes
}

pub fn failure_report() -> Value {
    json!({
        "type": "object",
        "description": "What went wrong",
        "properties": {"failure": {"type": "string"}},
        "required": ["failure"]
    })
}

pub fn report(outputs: Value) -> MockTurn {
    call("strands_structured_output", "report-1", outputs)
}

pub async fn recoveries() -> i64 {
    laravel::db::query!("SELECT count(*) FROM recoveries")
        .scalar::<i64>()
        .await
        .expect("the recoveries are counted")
        .expect("a count")
}
