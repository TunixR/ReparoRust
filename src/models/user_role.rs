use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::auth::roles::Role;

#[model]
pub struct UserRole {
    pub id: Uuid,
    pub user_id: Uuid,
    pub role: Role,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
