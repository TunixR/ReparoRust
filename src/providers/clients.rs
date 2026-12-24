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

pub trait ModelClients: Send + Sync {
    fn client(&self, model: &LanguageModel) -> laravel::Result<Arc<dyn Model>>;
}

#[derive(Default)]
pub struct SharedClients {
    clients: Mutex<HashMap<Uuid, (Option<Timestamp>, OpenAIModel)>>,
}

#[singleton(as = dyn ModelClients)]
async fn shared_clients() -> laravel::Result<SharedClients> {
    Ok(SharedClients::default())
}

impl ModelClients for SharedClients {
    fn client(&self, model: &LanguageModel) -> laravel::Result<Arc<dyn Model>> {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((updated_at, client)) = clients.get(&model.id)
            && *updated_at == model.updated_at
        {
            return Ok(Arc::new(client.clone()));
        }
        let client = connect(model)?;
        clients.insert(model.id, (model.updated_at, client.clone()));
        Ok(Arc::new(client))
    }
}

fn connect(model: &LanguageModel) -> laravel::Result<OpenAIModel> {
    let key = model
        .api_key
        .as_ref()
        .map_or(PLACEHOLDER_KEY, |key| key.as_str());
    let client = OpenAIModel::builder()
        .api(OpenAIApi::Chat)
        .model_id(&model.name)
        .api_key(key)
        .params(json!({"reasoning_effort": model.reasoning_effort}))
        .client_config(
            OpenAIClientConfig::builder()
                .base_url(&model.address)
                .build(),
        )
        .build()?;
    Ok(client)
}
