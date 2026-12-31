use laravel::auth::policy;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::models::{User, UserRole};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Administrator,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Permission {
    ManageUsers,
    ManageRobotKeys,
    ManageRecoveryConfiguration,
    DeleteRecoveries,
}

impl Role {
    fn permissions(self) -> &'static [Permission] {
        match self {
            Self::Administrator => &[
                Permission::ManageUsers,
                Permission::ManageRobotKeys,
                Permission::ManageRecoveryConfiguration,
                Permission::DeleteRecoveries,
            ],
        }
    }
}

pub struct PermissionPolicy;

#[policy]
impl PermissionPolicy {
    pub async fn holds(user: &User, permission: &Permission) -> laravel::Result<bool> {
        let roles = UserRole::query()
            .filter(UserRole::user_id.eq(user.id))
            .pluck(UserRole::role)
            .await?;
        Ok(roles
            .iter()
            .any(|role| role.permissions().contains(permission)))
    }
}
