use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

use super::home;
use crate::auth::sign_in_limit::SignInLimit;
use crate::models::User;

#[laravel::auth::page(login)]
pub async fn create() -> Page {
    inertia::render("SignIn", ())
}

#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[validate(required, max_length(255))]
    username: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
}

pub async fn store(auth: Auth<User>, form: ValidRequest<SignIn>) -> laravel::Result<Redirect> {
    let limit = SignInLimit::new(&form.username, &form.request().ip_network());
    limit.attempt().await?;
    let Some(user) = auth.validate(&form.username, &form.password).await? else {
        invalid!(username => "The username or the password is wrong.");
    };
    if !user.enabled {
        invalid!(username => "This User is disabled.");
    }
    limit.clear().await?;
    auth.login(&user).remember(form.remember).await?;
    Ok(Redirect::intended(home::show, ()))
}

pub async fn destroy(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout().await?;
    Ok(redirect!(create))
}
