use laravel::model::model;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Completed,
    Failed,
}

#[model]
pub struct GraphRun {
    pub id: Uuid,
    pub recovery_id: Uuid,
    pub graph_id: Option<Uuid>,
    pub status: RunStatus,
    pub last_step: Option<String>,
    pub failure_reason: Option<String>,
    pub answer: Option<Value>,
    pub configuration: Value,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}
