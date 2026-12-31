use laravel::model::create;
use serde_json::Value;

use super::payload::{CONTRACT_VERSION, RecoveryPayload};
use crate::gui_agent::action_definitions;
use crate::models::{Graph, GraphRun, Recovery, RobotKey, RunStatus};
use crate::traces::writes;

pub struct HandedOver {
    pub graph: Graph,
    pub recovery: Recovery,
    pub graph_run: GraphRun,
}

pub enum Refusal {
    UnsupportedContractVersion(String),
    InvalidPayload(String),
    NoRecoveryGraph,
    ServerShutdown,
    Internal,
}

impl Refusal {
    pub fn internal(error: laravel::Error) -> Self {
        laravel::report(error);
        Self::Internal
    }
}

pub async fn take(robot_key: &RobotKey, frame: &str) -> Result<HandedOver, Refusal> {
    let data: Value = serde_json::from_str(frame).map_err(|error| {
        Refusal::InvalidPayload(format!("The Recovery payload is not JSON: {error}"))
    })?;
    check_contract_version(&data)?;
    let payload: RecoveryPayload = serde_path_to_error::deserialize(data).map_err(|error| {
        let path = error.path().to_string();
        let inner = error.into_inner();
        Refusal::InvalidPayload(match path.as_str() {
            "." => format!("The Recovery payload is not valid: {inner}"),
            _ => format!("The Recovery payload is not valid at `{path}`: {inner}"),
        })
    })?;
    action_definitions::check(&payload.recovery_actions).map_err(Refusal::InvalidPayload)?;
    let graph = Graph::enabled_recovery_graph()
        .await
        .map_err(Refusal::internal)?
        .ok_or(Refusal::NoRecoveryGraph)?;
    record(robot_key, payload, graph)
        .await
        .map_err(Refusal::internal)
}

fn check_contract_version(data: &Value) -> Result<(), Refusal> {
    let sent = data.get("contract_version");
    if sent.and_then(Value::as_u64) == Some(CONTRACT_VERSION) {
        return Ok(());
    }
    let sent = sent.map_or_else(|| "none".to_owned(), Value::to_string);
    Err(Refusal::UnsupportedContractVersion(format!(
        "Reparo speaks robot contract version {CONTRACT_VERSION}, and the Robot sent version {sent}"
    )))
}

async fn record(
    robot_key: &RobotKey,
    payload: RecoveryPayload,
    graph: Graph,
) -> laravel::Result<HandedOver> {
    let configuration = serde_json::to_value(&graph)?;
    let graph_id = graph.id;
    let (recovery, graph_run) = writes::transaction(async move |_| {
        let recovery = create_recovery(robot_key, payload).await?;
        let graph_run = create!(GraphRun {
            recovery_id: recovery.id,
            graph_id: Some(graph_id),
            status: RunStatus::Running,
            configuration,
            started_at: laravel::now(),
        })
        .await?;
        Ok((recovery, graph_run))
    })
    .await?;
    Ok(HandedOver {
        graph,
        recovery,
        graph_run,
    })
}

async fn create_recovery(
    robot_key: &RobotKey,
    payload: RecoveryPayload,
) -> laravel::Result<Recovery> {
    let errored = payload.errored_act;
    create!(Recovery {
        robot_key_id: robot_key.id,
        process_name: payload.process_name,
        platform: payload.platform,
        os: payload.os,
        variables: payload.variables,
        ui_log: payload.ui_log,
        errored_case_id: errored.case_id,
        errored_activity_id: errored.activity_id,
        errored_activity_name: errored.activity_name,
        errored_event_id: errored.event_id,
        errored_event_name: errored.event_name,
        errored_task_id: errored.task_id,
        errored_action_type: errored.action_type,
        errored_application: errored.application,
        errored_input: errored.input,
        errored_error_code: errored.error_code,
        errored_error_description: errored.error_description,
        process_model: payload.model,
        recovery_actions: payload.recovery_actions,
        recovery_task: payload.recovery_task,
    })
    .await
}
