use laravel::crypt::Encrypted;
use laravel::model::{HasMany, model};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::Agent;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    OpenRouter,
    OpenAi,
    Vllm,
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
}

impl Provider {
    pub fn public_address(self) -> Option<&'static str> {
        match self {
            Self::OpenRouter => Some("https://openrouter.ai/api/v1"),
            Self::OpenAi => Some("https://api.openai.com/v1"),
            Self::Vllm | Self::OpenAiCompatible => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CoordinateSpace {
    ScreenshotPixels,
    #[serde(rename = "qwen2_5_resized")]
    Qwen25Resized,
    #[serde(rename = "normalized_1000")]
    Normalized1000,
}

#[model(table = "models")]
pub struct LanguageModel {
    pub id: Uuid,
    pub name: String,
    pub provider: Provider,
    pub address: String,
    pub reasoning_effort: Option<String>,
    pub coordinate_space: Option<CoordinateSpace>,
    #[default]
    pub takes_images: bool,
    pub max_images: Option<i32>,
    #[default]
    pub observation_tags: bool,
    #[serde(skip)]
    pub api_key: Option<Encrypted<String>>,
    pub input_price: Option<Decimal>,
    pub output_price: Option<Decimal>,
    #[has_many(foreign_key = "model_id")]
    pub agents: HasMany<Agent>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
