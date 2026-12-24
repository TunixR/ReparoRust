use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::gui_agent::action_definitions::RecoveryActionDefinition;
use crate::recovery::payload::UiLogEntry;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Unknown,
    Completed,
    NotCompleted,
}

#[model(table = "recoveries")]
pub struct Recovery {
    pub id: Uuid,
    pub robot_key_id: Uuid,
    pub process_name: String,
    pub platform: String,
    pub os: String,
    pub variables: Json<Map<String, Value>>,
    pub ui_log: Json<Vec<UiLogEntry>>,
    pub errored_case_id: String,
    pub errored_activity_id: Option<String>,
    pub errored_activity_name: Option<String>,
    pub errored_event_id: String,
    pub errored_event_name: Option<String>,
    pub errored_task_id: Option<String>,
    pub errored_action_type: String,
    pub errored_application: Option<String>,
    pub errored_input: Option<String>,
    pub errored_error_code: String,
    pub errored_error_description: String,
    pub process_model: String,
    pub recovery_actions: Json<Vec<RecoveryActionDefinition>>,
    pub recovery_task: Option<String>,
    pub claimed_success: Option<bool>,
    #[default]
    pub run_outcome: RunOutcome,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Recovery {
    pub fn inputs(&self) -> Value {
        json!({
            "process_name": self.process_name,
            "platform": self.platform,
            "os": self.os,
            "variables": self.variables,
            "ui_log": self.ui_log,
            "errored_act": self.errored_act(),
            "model": self.process_model,
        })
    }

    fn errored_act(&self) -> Value {
        json!({
            "case_id": self.errored_case_id,
            "activity_id": self.errored_activity_id,
            "activity_name": self.errored_activity_name,
            "event_id": self.errored_event_id,
            "event_name": self.errored_event_name,
            "task_id": self.errored_task_id,
            "action_type": self.errored_action_type,
            "application": self.errored_application,
            "input": self.errored_input,
            "error_code": self.errored_error_code,
            "error_description": self.errored_error_description,
        })
    }
}
