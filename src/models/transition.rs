use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

#[model]
pub struct Transition {
    pub id: Uuid,
    pub source_step_id: Uuid,
    pub target_step_id: Uuid,
    pub priority: i32,
    pub condition: Option<Value>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
