use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page};
use laravel::model::update;
use laravel::prelude::*;

use super::account;
use crate::models::User;

pub async fn edit() -> Page {
    inertia::render("ChangePassword", ())
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewPassword {
    #[validate(required, current_password)]
    current_password: Password,
    #[validate(required, password, different(current_password))]
    password: Password,
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    auth: Auth<User>,
    Valid(form): Valid<NewPassword>,
) -> laravel::Result<Redirect> {
    db::transaction(async |_| {
        auth.update_password(&form.password).await?;
        update!(user {
            must_change_password: false
        })
        .await
    })
    .await?;
    Ok(redirect!(account::show))
}
