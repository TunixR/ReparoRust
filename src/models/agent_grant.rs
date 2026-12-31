use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model]
pub struct AgentGrant {
    pub id: Uuid,
    pub agent_id: Uuid,
    pub called_agent_id: Uuid,
    pub max_calls: i32,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
