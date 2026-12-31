use laravel::db;
use laravel::time::{Timestamp, civil};
use schemars::JsonSchema;
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::gui_agent::action_definitions::RecoveryActionDefinition;

pub const CONTRACT_VERSION: u64 = 4;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryPayload {
    #[serde(rename = "contract_version")]
    _contract_version: u64,
    pub process_name: String,
    pub platform: String,
    pub os: String,
    #[serde(default)]
    pub variables: Map<String, Value>,
    pub ui_log: Vec<UiLogEntry>,
    pub errored_act: ErroredAct,
    #[serde(deserialize_with = "not_blank")]
    pub model: String,
    pub recovery_actions: Vec<RecoveryActionDefinition>,
    #[serde(default, deserialize_with = "blank_as_none")]
    pub recovery_task: Option<String>,
}

macro_rules! event {
    ($(#[$meta:meta])* pub struct $name:ident { $($own:tt)* }) => {
        $(#[$meta])*
        #[serde(deny_unknown_fields)]
        pub struct $name {
            #[serde(deserialize_with = "required_id")]
            pub case_id: String,
            #[serde(deserialize_with = "optional_id")]
            pub activity_id: Option<String>,
            #[serde(deserialize_with = "Option::deserialize")]
            pub activity_name: Option<String>,
            #[serde(deserialize_with = "required_id")]
            pub event_id: String,
            #[serde(deserialize_with = "Option::deserialize")]
            pub event_name: Option<String>,
            #[serde(default, deserialize_with = "optional_id")]
            pub task_id: Option<String>,
            pub action_type: String,
            #[serde(deserialize_with = "Option::deserialize")]
            pub application: Option<String>,
            #[serde(deserialize_with = "Option::deserialize")]
            pub input: Option<String>,
            $($own)*
        }
    };
}

event! {
    #[derive(Clone, Debug, Deserialize, Serialize, JsonSchema, db::Json)]
    pub struct UiLogEntry {
        #[serde(deserialize_with = "Option::deserialize")]
        pub ui_element_target: Option<String>,
        pub ui_group: Option<String>,
        #[serde(deserialize_with = "iso_8601")]
        pub timestamp: String,
        #[serde(deserialize_with = "Option::deserialize")]
        pub previous_state: Option<String>,
        #[serde(deserialize_with = "Option::deserialize")]
        pub current_state: Option<String>,
    }
}

event! {
    #[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
    pub struct ErroredAct {
        pub error_code: String,
        pub error_description: String,
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Id {
    Text(String),
    Number(i64),
}

impl Id {
    fn into_text(self) -> String {
        match self {
            Self::Text(text) => text,
            Self::Number(number) => number.to_string(),
        }
    }
}

fn required_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let id = Id::deserialize(deserializer)
        .map_err(|_| de::Error::custom("an id must be a string or an integer"))?
        .into_text();
    if id.trim().is_empty() {
        return Err(de::Error::custom("an id must not be blank"));
    }
    Ok(id)
}

fn optional_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let id = Option::<Id>::deserialize(deserializer)
        .map_err(|_| de::Error::custom("an id must be a string, an integer or null"))?;
    Ok(id.map(Id::into_text).filter(|id| !id.trim().is_empty()))
}

fn not_blank<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let text = String::deserialize(deserializer)?;
    if text.trim().is_empty() {
        return Err(de::Error::custom("must not be blank"));
    }
    Ok(text)
}

fn blank_as_none<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    Ok(text.filter(|text| !text.trim().is_empty()))
}

fn iso_8601<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let text = String::deserialize(deserializer)?;
    let with_offset = text.parse::<Timestamp>().is_ok();
    let without_offset = text.parse::<civil::DateTime>().is_ok();
    if !(with_offset || without_offset) {
        return Err(de::Error::custom("must be an ISO-8601 date and time"));
    }
    Ok(text)
}
