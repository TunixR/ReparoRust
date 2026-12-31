use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use serde::Serialize;

use crate::auth::roles::{Permission, PermissionPolicy};
use crate::models::{LanguageModel, User};
use crate::providers::model_details::{self, ModelDetails};
use crate::providers::prices::{self, Prices};

const PRICES_AT_ONCE: usize = 10;

#[derive(Serialize)]
struct PricedModel {
    #[serde(flatten)]
    model: LanguageModel,
    price: Option<Prices>,
}

pub async fn index() -> laravel::Result<Page> {
    let models = LanguageModel::query()
        .order_by(LanguageModel::name)
        .get()
        .await?;
    let models = task::map(models, PRICES_AT_ONCE, async |model| {
        let price = prices::current(&model).await;
        Ok::<_, laravel::Error>(PricedModel { model, price })
    });
    Ok(inertia::render(
        "Models",
        props! { models => models.await? },
    ))
}

pub async fn store(user: Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    authorize(&user).await?;
    request.parse::<ModelDetails>()?.add().await?;
    Ok(redirect!(index))
}

pub async fn update(
    user: Authenticated<User>,
    mut language_model: LanguageModel,
    request: Request,
) -> laravel::Result<Redirect> {
    authorize(&user).await?;
    let details = request.parse::<ModelDetails>()?;
    details.change(&mut language_model).await?;
    Ok(redirect!(index))
}

pub async fn destroy(
    user: Authenticated<User>,
    language_model: LanguageModel,
) -> laravel::Result<Redirect> {
    authorize(&user).await?;
    model_details::delete(language_model).await?;
    Ok(redirect!(index))
}

async fn authorize(user: &User) -> laravel::Result<()> {
    let permission = &Permission::ManageRecoveryConfiguration;
    user.authorize(PermissionPolicy::holds, permission).await
}
