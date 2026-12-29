use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::singleton;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::json;
use strands::models::Model;
use strands::models::openai::{OpenAIApi, OpenAIClientConfig, OpenAIModel};

use crate::models::LanguageModel;

const PLACEHOLDER_KEY: &str = "no-key";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallsPerReply {
    One,
    Several,
}

type ClientKey = (Uuid, CallsPerReply);

pub trait ModelClients: Send + Sync {
    fn client(
        &self,
        model: &LanguageModel,
        calls: CallsPerReply,
    ) -> laravel::Result<Arc<dyn Model>>;
}

#[derive(Default)]
pub struct SharedClients {
    clients: Mutex<HashMap<ClientKey, (Option<Timestamp>, OpenAIModel)>>,
}

#[singleton(as = dyn ModelClients)]
async fn shared_clients() -> laravel::Result<SharedClients> {
    Ok(SharedClients::default())
}

impl ModelClients for SharedClients {
    fn client(
        &self,
        model: &LanguageModel,
        calls: CallsPerReply,
    ) -> laravel::Result<Arc<dyn Model>> {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((updated_at, client)) = clients.get(&(model.id, calls))
            && *updated_at == model.updated_at
        {
            return Ok(Arc::new(client.clone()));
        }
        let client = connect(model, calls)?;
        clients.insert((model.id, calls), (model.updated_at, client.clone()));
        Ok(Arc::new(client))
    }
}

fn connect(model: &LanguageModel, calls: CallsPerReply) -> laravel::Result<OpenAIModel> {
    let key = model
        .api_key
        .as_ref()
        .map_or(PLACEHOLDER_KEY, |key| key.as_str());
    let mut params = json!({"reasoning_effort": model.reasoning_effort});
    if calls == CallsPerReply::One {
        params["parallel_tool_calls"] = false.into();
    }
    let client = OpenAIModel::builder()
        .api(OpenAIApi::Chat)
        .model_id(&model.name)
        .api_key(key)
        .params(params)
        .client_config(
            OpenAIClientConfig::builder()
                .base_url(&model.address)
                .build(),
        )
        .build()?;
    Ok(client)
}
