use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use super::Tool;

#[model]
pub struct ToolGrant {
    pub id: Uuid,
    pub agent_id: Uuid,
    pub tool_id: Uuid,
    #[belongs_to]
    pub tool: BelongsTo<Tool>,
    pub max_calls: i32,
    #[default]
    pub required: bool,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
