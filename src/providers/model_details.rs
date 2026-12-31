use laravel::db::Builder;
use laravel::model::{create, update};
use laravel::numeric::Decimal;
use laravel::validation::{InvalidInput, Sometimes, Validate, ValidationError, invalid};

use crate::models::{Agent, CoordinateSpace, LanguageModel, Provider};

#[laravel::input(fills = LanguageModel)]
pub struct ModelDetails {
    #[validate(required, max_length(255))]
    name: String,
    provider: Provider,
    #[fill(skip)]
    #[validate(
        required,
        url("http", "https"),
        not_regex(r"(?i)\Ahttps?:/*[^/?#]*@")
            .message("The address can't hold a username or a password: give the API key by itself."),
        max_length(255)
    )]
    address: Option<String>,
    #[validate(
        required_if(provider, [Provider::OpenRouter, Provider::OpenAi]),
        label = "API key"
    )]
    api_key: Sometimes<Option<String>>,
    #[serde(default)]
    takes_images: bool,
    #[validate(required_if(takes_images, true), min_value(1))]
    max_images: Option<i32>,
    coordinate_space: Option<CoordinateSpace>,
    #[serde(default)]
    observation_tags: bool,
    #[validate(
        prohibited_if(provider, Provider::OpenRouter)
            .message("OpenRouter publishes the prices of its Models, so the :attribute stays empty."),
        required_with(output_price),
        between(0, 999_999)
    )]
    input_price: Option<Decimal>,
    #[validate(
        prohibited_if(provider, Provider::OpenRouter)
            .message("OpenRouter publishes the prices of its Models, so the :attribute stays empty."),
        required_with(input_price),
        between(0, 999_999)
    )]
    output_price: Option<Decimal>,
}

impl ModelDetails {
    pub async fn add(mut self) -> laravel::Result<LanguageModel> {
        self.complete(None);
        self.validate().await?;
        let address = self.address.take().unwrap_or_default();
        create!(LanguageModel { address, ..self }).await
    }

    pub async fn change(mut self, model: &mut LanguageModel) -> laravel::Result<()> {
        let stored_key = model.api_key.as_ref().map(|key| key.as_str().to_owned());
        let keeps_key = self.api_key.is_missing() && stored_key.is_some();
        self.complete(stored_key);
        let mut errors = match self.validate().await {
            Ok(()) => InvalidInput::new(),
            Err(ValidationError::Invalid(errors)) => errors,
            Err(ValidationError::Failed(error)) => return Err(error),
        };
        let address = self.address.take().unwrap_or_default();
        if keeps_key && address != model.address {
            let reason = "Give the API key again, because the address changes.";
            errors.add("api_key", reason);
        }
        let in_need = model.agents().filter(Agent::needs_images.eq(true));
        if !self.takes_images
            && let Some(agents) = names(in_need).await?
        {
            let reason = format!("Agents that need images use this Model: {agents}.");
            errors.add("takes_images", reason);
        }
        if !errors.is_empty() {
            return Err(errors.into());
        }
        update!(model { address, ..self }).await
    }

    fn complete(&mut self, stored_key: Option<String>) {
        if self.address.is_none() {
            self.address = self.provider.public_address().map(Into::into);
        }
        if self.api_key.is_missing() {
            self.api_key = Sometimes::Present(stored_key);
        }
    }
}

pub async fn delete(model: LanguageModel) -> laravel::Result<()> {
    if let Some(agents) = names(model.agents()).await? {
        invalid!(model => format!("Agents use this Model: {agents}."));
    }
    model.delete().await?;
    Ok(())
}

async fn names(agents: Builder<Agent>) -> laravel::Result<Option<String>> {
    let names = agents.order_by(Agent::name).pluck(Agent::name).await?;
    Ok((!names.is_empty()).then(|| names.join(", ")))
}
