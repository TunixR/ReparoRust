use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

use super::LanguageModel;

#[model]
pub struct Agent {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub prompt: String,
    #[default]
    pub enabled: bool,
    pub inputs: Value,
    pub outputs: Option<Value>,
    pub model_id: Uuid,
    #[belongs_to]
    pub model: BelongsTo<LanguageModel>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
