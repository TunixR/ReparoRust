use laravel::model::model;
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

#[model]
pub struct AgentRun {
    pub id: Uuid,
    pub recovery_id: Uuid,
    pub step_run_id: Option<Uuid>,
    pub parent_run_id: Option<Uuid>,
    pub agent_id: Uuid,
    pub inputs: Value,
    pub output: Option<Value>,
    pub input_tokens: Option<i64>,
    pub cached_input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub input_price: Option<Decimal>,
    pub cached_input_price: Option<Decimal>,
    pub output_price: Option<Decimal>,
    pub cost: Option<Decimal>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}
