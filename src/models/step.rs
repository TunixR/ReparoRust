use std::collections::BTreeMap;

use laravel::db::Json;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use super::{Agent, Transition};

#[model]
pub struct Step {
    pub id: Uuid,
    pub graph_id: Uuid,
    pub agent_id: Uuid,
    #[belongs_to]
    pub agent: BelongsTo<Agent>,
    pub name: String,
    #[default]
    pub input_map: Json<BTreeMap<String, String>>,
    #[default]
    pub is_first: bool,
    #[has_many(foreign_key = "source_step_id")]
    pub transitions: HasMany<Transition>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
