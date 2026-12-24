use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use super::Agent;

#[model]
pub struct Step {
    pub id: Uuid,
    pub graph_id: Uuid,
    pub agent_id: Uuid,
    #[belongs_to]
    pub agent: BelongsTo<Agent>,
    pub name: String,
    #[default]
    pub is_first: bool,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
