use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

#[model]
pub struct AgentRun {
    pub id: Uuid,
    pub recovery_id: Uuid,
    pub step_run_id: Uuid,
    pub agent_id: Uuid,
    pub inputs: Value,
    pub output: Option<Value>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}
