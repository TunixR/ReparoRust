use laravel::db::Builder;
use laravel::model::{BelongsTo, HasMany, Relation, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{AgentGrant, LanguageModel, ToolGrant};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentType {
    Reasons,
    ActsOnUi,
}

#[model]
pub struct Agent {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    #[default]
    pub r#type: AgentType,
    pub prompt: String,
    #[default]
    pub enabled: bool,
    #[default]
    pub needs_images: bool,
    pub inputs: Value,
    pub outputs: Option<Value>,
    pub model_id: Uuid,
    #[belongs_to]
    pub model: BelongsTo<LanguageModel>,
    #[has_many]
    pub tool_grants: HasMany<ToolGrant>,
    #[has_many]
    pub agent_grants: HasMany<AgentGrant>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Agent {
    pub fn ready_to_run(query: Builder<Self>) -> Builder<Self> {
        query
            .with(Self::model)
            .with(Self::tool_grants.with(ToolGrant::tool))
            .with(Self::agent_grants)
    }

    pub fn uses_its_grants(&self) -> bool {
        self.r#type == AgentType::Reasons
    }
}
