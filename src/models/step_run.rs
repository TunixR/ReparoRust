use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

use super::RunStatus;

#[model]
pub struct StepRun {
    pub id: Uuid,
    pub graph_run_id: Uuid,
    pub position: i32,
    pub step_name: String,
    pub condition: Option<Value>,
    pub status: RunStatus,
    pub error: Option<String>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}
