use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use super::UserRole;

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: Uuid,
    #[auth(username)]
    pub username: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[default]
    pub enabled: bool,
    #[default]
    pub must_change_password: bool,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    #[has_many]
    pub roles: HasMany<UserRole>,
}
