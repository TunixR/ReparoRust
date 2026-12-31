use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

use crate::traces::screenshots::Screenshot;

#[model]
pub struct PerformedAction {
    pub id: Uuid,
    pub agent_run_id: Uuid,
    pub name: String,
    pub model_inputs: Value,
    pub robot_inputs: Value,
    pub worked: Option<bool>,
    pub observation_text: Option<String>,
    pub screenshot: Option<Screenshot>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}
