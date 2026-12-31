use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::auth::robot_keys;
use crate::auth::roles::{Permission, PermissionPolicy};
use crate::models::{Recovery, RobotKey, User};

pub async fn index() -> laravel::Result<Page> {
    let robot_keys = RobotKey::query()
        .order_by(RobotKey::id.desc())
        .get()
        .await?;
    Ok(inertia::render("RobotKeys", props! { robot_keys }))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewRobotKey {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required)]
    description: String,
}

pub async fn store(user: Authenticated<User>, request: Request) -> laravel::Result<Page> {
    authorize(&user).await?;
    let form: NewRobotKey = request.validate().await?;
    let issued = robot_keys::issue(&form.name, &form.description).await?;
    Ok(index().await?.flash("robot_key", issued.plaintext))
}

pub async fn enable(user: Authenticated<User>, robot_key: RobotKey) -> laravel::Result<Redirect> {
    set_enabled(&user, robot_key, true).await
}

pub async fn disable(user: Authenticated<User>, robot_key: RobotKey) -> laravel::Result<Redirect> {
    set_enabled(&user, robot_key, false).await
}

pub async fn destroy(user: Authenticated<User>, robot_key: RobotKey) -> laravel::Result<Redirect> {
    authorize(&user).await?;
    let used = Recovery::query()
        .filter(Recovery::robot_key_id.eq(robot_key.id))
        .exists()
        .await?;
    if used {
        invalid!(
            robot_key => "A run was handed over with this Robot key, so it can only be disabled."
        );
    }
    robot_key.delete().await?;
    Ok(redirect!(index))
}

async fn set_enabled(
    user: &User,
    mut robot_key: RobotKey,
    enabled: bool,
) -> laravel::Result<Redirect> {
    authorize(user).await?;
    update!(robot_key { enabled }).await?;
    Ok(redirect!(index))
}

async fn authorize(user: &User) -> laravel::Result<()> {
    user.authorize(PermissionPolicy::holds, &Permission::ManageRobotKeys)
        .await
}
