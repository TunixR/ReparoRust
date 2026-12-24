use laravel::model::model;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Sender {
    Backend,
    Model,
}

#[model]
pub struct Message {
    pub id: Uuid,
    pub agent_run_id: Uuid,
    pub position: i32,
    pub sender: Sender,
    pub content: Value,
    pub sent_at: Timestamp,
}
