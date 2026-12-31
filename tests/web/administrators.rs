use laravel::testing::prelude::*;

use crate::support;

#[laravel::test]
async fn an_added_administrator_need_not_change_their_password(app: Application) {
    support::add_administrator(&app, "ada").await;

    app.assert_database_has(
        "users",
        json!({ "username": "ada", "must_change_password": false }),
    )
    .await;
}

#[laravel::test]
async fn an_administrator_is_refused_with_every_reason(app: Application) -> laravel::Result<()> {
    support::add_user("ada").await?;

    app.command_args(["administrator:add", "ada"])
        .expects_password("Password", "short")
        .await
        .assert_failed()
        .assert_error_output_contains("username has already been taken")
        .assert_error_output_contains("at least 8 characters")
        .assert_error_output_contains("uppercase")
        .assert_error_output_contains("symbol");

    app.assert_database_count("users", 1).await;
    Ok(())
}
