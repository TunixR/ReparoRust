use laravel::cache;
use laravel::http::client;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use strands::models::streaming::Usage;

use crate::models::{LanguageModel, Provider};

const OPENROUTER_MODEL: &str = "https://openrouter.ai/api/v1/model/{+name}";
const TOKENS_PER_PRICE: i64 = 1_000_000;

#[derive(Serialize, Deserialize)]
pub struct Prices {
    pub input: Decimal,
    pub cached_input: Decimal,
    pub output: Decimal,
}

impl Prices {
    pub fn cost_of(&self, usage: &Usage) -> Decimal {
        let input = Decimal::from(usage.input_tokens);
        let cached = Decimal::from(cached_tokens(usage));
        let output = Decimal::from(usage.output_tokens);
        let total =
            (input - &cached) * &self.input + cached * &self.cached_input + output * &self.output;
        total / Decimal::from(TOKENS_PER_PRICE)
    }
}

pub fn cached_tokens(usage: &Usage) -> u64 {
    usage.cache_read_input_tokens.unwrap_or_default()
}

pub async fn current(model: &LanguageModel) -> Option<Prices> {
    match model.provider {
        Provider::OpenRouter => published(&model.name).await,
        Provider::OpenAi | Provider::Vllm | Provider::OpenAiCompatible => priced_by_hand(model),
    }
}

fn priced_by_hand(model: &LanguageModel) -> Option<Prices> {
    let input = model.input_price.clone()?;
    Some(Prices {
        cached_input: input.clone(),
        input,
        output: model.output_price.clone()?,
    })
}

async fn published(name: &str) -> Option<Prices> {
    let last_known = format!("prices:last-known:{name}");
    let read = cache::remember(&format!("prices:{name}"), 1.hour(), async || {
        let prices = read_published(name).await?;
        cache::put(&last_known, &prices, 1.year()).await?;
        Ok(prices)
    })
    .await;
    match read {
        Ok(prices) => prices,
        Err(error) => {
            tracing::warn!(
                model = name,
                %error,
                "The published price of a Model can't be read"
            );
            cache::get::<Option<Prices>>(&last_known).await.ok()??
        }
    }
}

#[derive(Deserialize)]
struct Listing {
    data: ListedModel,
}

#[derive(Deserialize)]
struct ListedModel {
    pricing: PricesPerToken,
}

#[derive(Deserialize)]
struct PricesPerToken {
    prompt: Decimal,
    completion: Decimal,
    input_cache_read: Option<Decimal>,
}

async fn read_published(name: &str) -> laravel::Result<Option<Prices>> {
    let listing: Listing = client::get(OPENROUTER_MODEL)
        .url_parameters([("name", name)])
        .timeout(3.seconds())
        .ensure_successful()
        .await?
        .json()?;
    let listed = listing.data.pricing;
    let varies = listed.prompt < Decimal::from(0) || listed.completion < Decimal::from(0);
    if varies {
        return Ok(None);
    }
    let per_million = |price: Decimal| price * Decimal::from(TOKENS_PER_PRICE);
    Ok(Some(Prices {
        cached_input: per_million(
            listed
                .input_cache_read
                .unwrap_or_else(|| listed.prompt.clone()),
        ),
        input: per_million(listed.prompt),
        output: per_million(listed.completion),
    }))
}
