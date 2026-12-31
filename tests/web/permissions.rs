use app::testing::{Permission, PermissionPolicy, User};
use laravel::auth::{Authenticate, Authenticated};
use laravel::testing::prelude::*;

use crate::support;

const RESERVED: [Permission; 4] = [
    Permission::ManageUsers,
    Permission::ManageRobotKeys,
    Permission::ManageRecoveryConfiguration,
    Permission::DeleteRecoveries,
];

async fn reserved(
    user: Authenticated<User>,
    Params(position): Params<usize>,
) -> laravel::Result<&'static str> {
    user.authorize(PermissionPolicy::holds, &RESERVED[position])
        .await?;
    Ok("done")
}

fn app_with_reserved_actions() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .post("/reserved/{position}", reserved)
                    .middleware(Authenticate);
            });
        })
        .create()
}

#[laravel::test(app = app_with_reserved_actions)]
async fn an_administrator_may_do_everything_reserved(app: Application) {
    support::add_administrator(&app, "ada").await;
    let browser = support::sign_in(&app, "ada", support::PASSWORD).await;

    for position in 0..RESERVED.len() {
        app.post(format!("/reserved/{position}"))
            .with_cookies_from(&browser)
            .await
            .assert_ok();
    }
}

#[laravel::test(app = app_with_reserved_actions)]
async fn a_user_without_the_role_is_denied_with_the_error_page(
    app: Application,
) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    for position in 0..RESERVED.len() {
        app.post(format!("/reserved/{position}"))
            .with_cookies_from(&browser)
            .await
            .assert_forbidden()
            .assert_inertia()
            .component("Error")
            .equals("error.status", 403);
    }
    Ok(())
}
