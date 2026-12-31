use laravel::auth::UserProvider;
use laravel::db;
use laravel::hash::{Password, PasswordHash};
use laravel::model::create;
use laravel::str::Uuid;
use laravel::validation::{PasswordRule, Validate};

use super::roles::Role;
use crate::models::{User, UserRole};

pub const PASSWORD_RULE: PasswordRule = PasswordRule::min(8).max(64).mixed_case().symbols();

#[derive(Validate)]
pub struct NewAccount {
    #[validate(required, max_length(255), unique(User::username))]
    pub username: String,
    #[validate(required, password)]
    pub password: Password,
}

pub async fn add_administrator(account: &NewAccount) -> laravel::Result<()> {
    db::transaction(async |_| {
        let user = create!(User {
            username: &account.username,
            password: &account.password,
        })
        .await?;
        create!(UserRole {
            user_id: user.id,
            role: Role::Administrator,
        })
        .await?;
        Ok(())
    })
    .await
}

pub struct Accounts;

impl UserProvider for Accounts {
    type User = User;

    async fn find(&self, id: &Uuid) -> laravel::Result<Option<User>> {
        User::first_where(User::id.eq(*id) & User::enabled.eq(true)).await
    }

    async fn find_for_login(&self, username: &str) -> laravel::Result<Option<User>> {
        User::first_where(User::username.eq(username)).await
    }

    async fn update_password(&self, user: &User, password: &PasswordHash) -> laravel::Result<()> {
        User::query()
            .filter(User::id.eq(user.id))
            .update()
            .password(password)
            .await?;
        Ok(())
    }

    async fn update_remember_token(&self, user: &User, token: &str) -> laravel::Result<()> {
        User::query()
            .filter(User::id.eq(user.id))
            .update()
            .remember_token(token)
            .await?;
        Ok(())
    }
}
