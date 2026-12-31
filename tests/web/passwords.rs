use laravel::testing::prelude::*;

use crate::support;

const NEW: &str = "Another-Horse";

async fn assert_still_the_old_password(app: &Application) {
    support::sign_in(app, "ada", support::PASSWORD)
        .await
        .assert_authenticated();
}

#[laravel::test]
async fn changing_the_password_ends_every_other_session(app: Application) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;
    let elsewhere = support::sign_in(&app, "ada", support::PASSWORD).await;

    let changed = support::change_password(&app, &browser, support::PASSWORD, NEW).await;

    changed.assert_redirect_to("/account");
    support::assert_session_open(&app, &changed).await;
    support::assert_session_ended(&app, &elsewhere).await;
    support::sign_in(&app, "ada", support::PASSWORD)
        .await
        .assert_guest();
    support::sign_in(&app, "ada", NEW)
        .await
        .assert_authenticated();
    Ok(())
}

#[laravel::test]
async fn a_change_without_the_right_current_password_is_refused(
    app: Application,
) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    for (current, reason) in [
        ("", "The current password field is required."),
        ("Wrong-Horse", "The password is incorrect."),
    ] {
        support::change_password(&app, &browser, current, NEW)
            .await
            .assert_redirect_back_with_errors(&["current_password"])
            .assert_invalid_messages(&[("current_password", reason)]);
    }

    assert_still_the_old_password(&app).await;
    Ok(())
}

#[laravel::test]
async fn an_invalid_new_password_is_refused_with_the_reason(
    app: Application,
) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    for (password, reason) in [
        ("Horse-7", "8 characters"),
        (&format!("Horse-{}", "x".repeat(59)), "64 characters"),
        (&format!("Horse-{}", "ñ".repeat(58)), "72 bytes"),
        ("another-horse", "uppercase"),
        ("ANOTHER-HORSE", "lowercase"),
        ("AnotherHorse7", "symbol"),
        (support::PASSWORD, "different"),
    ] {
        let refused = support::change_password(&app, &browser, support::PASSWORD, password).await;

        refused.assert_redirect_back_with_errors(&["password"]);
        app.get("/account/password")
            .with_cookies_from(&refused)
            .await
            .assert_ok()
            .assert_see_text(reason);
    }

    assert_still_the_old_password(&app).await;
    Ok(())
}

#[laravel::test]
async fn the_shortest_and_longest_passwords_are_accepted(app: Application) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;
    let shortest = "Horse-78";
    let longest = format!("Horse-{}", "x".repeat(58));

    let changed = support::change_password(&app, &browser, support::PASSWORD, shortest).await;
    support::change_password(&app, &changed, shortest, &longest)
        .await
        .assert_redirect_to("/account");

    support::sign_in(&app, "ada", &longest)
        .await
        .assert_authenticated();
    Ok(())
}
