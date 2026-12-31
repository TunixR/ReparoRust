use laravel::testing::prelude::*;

use crate::support;

#[laravel::test]
async fn an_added_administrator_signs_in_and_stays_signed_in(app: Application) {
    support::add_administrator(&app, "ada").await;

    let signed_in = support::sign_in(&app, "ada", support::PASSWORD).await;

    signed_in.assert_redirect_to("/");
    support::open_home_with_copied_cookies(&app, &signed_in)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Home")
        .equals("user.username", "ada");
}

#[laravel::test]
async fn every_page_outside_a_session_is_refused(app: Application) {
    support::assert_sent_to_sign_in(&app.get("/").await);
    support::assert_sent_to_sign_in(&app.get("/robot-keys").await);
    support::assert_sent_to_sign_in(&app.get("/no-such-page").await);
    app.get("/")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn signing_in_opens_the_page_that_was_refused(app: Application) -> laravel::Result<()> {
    support::add_user("ada").await?;
    let refused = app.get("/recoveries").await;

    app.post("/sign-in")
        .with_cookies_from(&refused)
        .form([("username", "ada"), ("password", support::PASSWORD)])
        .await
        .assert_redirect_to("/recoveries");
    Ok(())
}

#[laravel::test]
async fn disabling_a_user_ends_their_open_session(app: Application) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    support::disable("ada").await?;

    support::assert_session_ended(&app, &browser).await;
    Ok(())
}

#[laravel::test]
async fn signing_out_ends_the_session_even_for_a_copied_cookie(
    app: Application,
) -> laravel::Result<()> {
    let copied = support::sign_in_user(&app, "ada").await?;

    app.post("/sign-out")
        .with_cookies_from(&copied)
        .await
        .assert_redirect_to("/sign-in");

    support::assert_session_ended(&app, &copied).await;
    Ok(())
}

#[laravel::test]
async fn signing_out_without_a_session_is_accepted(app: Application) {
    app.post("/sign-out").await.assert_redirect_to("/sign-in");
}

#[laravel::test]
async fn a_session_lasts_a_day_from_its_last_use(app: Application) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    app.travel(23.hours());
    support::assert_session_open(&app, &browser).await;
    app.travel(23.hours());
    support::assert_session_open(&app, &browser).await;
    app.travel((24 * 60 + 1).minutes());
    support::assert_session_ended(&app, &browser).await;
    Ok(())
}
