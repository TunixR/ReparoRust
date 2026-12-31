use laravel::auth::{Auth, Authenticated};
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use super::sessions;
use crate::models::{User, UserRole};

pub async fn show(user: Authenticated<User>) -> laravel::Result<Page> {
    let roles = user.roles().pluck(UserRole::role).await?;
    Ok(inertia::render("Account", props! { roles }))
}

#[laravel::input(fills = User)]
#[validate(authenticated)]
pub struct NewUsername {
    #[validate(required, max_length(255), unique(User::username, ignore = user))]
    username: String,
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<NewUsername>,
) -> laravel::Result<Redirect> {
    update!(user { ..form }).await?;
    Ok(redirect!(show))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
) -> laravel::Result<Redirect> {
    user.delete().await?;
    auth.logout().await?;
    Ok(redirect!(sessions::create))
}
