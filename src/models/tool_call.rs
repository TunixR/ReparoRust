use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

#[model]
pub struct ToolCall {
    pub id: Uuid,
    pub agent_run_id: Uuid,
    pub name: String,
    pub inputs: Value,
    pub output: Option<String>,
    pub succeeded: Option<bool>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}
