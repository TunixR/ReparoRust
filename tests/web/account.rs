use laravel::db;
use laravel::testing::prelude::*;

use crate::support;

#[laravel::test]
async fn a_user_sees_their_username_and_roles(app: Application) -> laravel::Result<()> {
    support::add_administrator(&app, "ada").await;
    let administrator = support::sign_in(&app, "ada", support::PASSWORD).await;
    let user = support::sign_in_user(&app, "grace").await?;

    for (browser, username, roles) in [
        (administrator, "ada", json!(["administrator"])),
        (user, "grace", json!([])),
    ] {
        app.get("/account")
            .with_cookies_from(&browser)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Account")
            .equals("user.username", username)
            .equals("roles", roles);
    }
    Ok(())
}

#[laravel::test]
async fn a_user_gives_themselves_a_new_username(app: Application) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    app.patch("/account")
        .with_cookies_from(&browser)
        .form([("username", "lovelace")])
        .await
        .assert_redirect_to("/account");

    support::assert_session_open(&app, &browser).await;
    support::sign_in(&app, "lovelace", support::PASSWORD)
        .await
        .assert_authenticated();
    support::sign_in(&app, "ada", support::PASSWORD)
        .await
        .assert_guest();
    Ok(())
}

#[laravel::test]
async fn a_username_that_is_taken_empty_or_too_long_is_refused(
    app: Application,
) -> laravel::Result<()> {
    support::add_user("grace").await?;
    let browser = support::sign_in_user(&app, "ada").await?;

    for (username, reason) in [
        ("grace", "The username has already been taken."),
        ("", "The username field is required."),
        (
            &"a".repeat(256),
            "The username field must not be greater than 255 characters.",
        ),
    ] {
        app.patch("/account")
            .with_cookies_from(&browser)
            .from("/account")
            .form([("username", username)])
            .await
            .assert_redirect_back_with_errors(&["username"])
            .assert_invalid_messages(&[("username", reason)]);
    }

    app.assert_database_has("users", json!({ "username": "ada" }))
        .await;
    Ok(())
}

#[laravel::test]
async fn a_user_may_keep_their_username(app: Application) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    app.patch("/account")
        .with_cookies_from(&browser)
        .form([("username", "ada")])
        .await
        .assert_redirect_to("/account")
        .assert_valid(&["username"]);
    Ok(())
}

#[laravel::test]
async fn a_deleted_account_is_gone_with_all_its_sessions(app: Application) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;
    let elsewhere = support::sign_in(&app, "ada", support::PASSWORD).await;

    app.delete("/account")
        .with_cookies_from(&browser)
        .await
        .assert_redirect_to("/sign-in");

    app.assert_database_count("users", 0).await;
    let sessions_left = db::query!("SELECT count(*) FROM sessions WHERE user_id IS NOT NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(sessions_left, Some(0));
    support::assert_session_ended(&app, &browser).await;
    support::assert_session_ended(&app, &elsewhere).await;
    Ok(())
}
