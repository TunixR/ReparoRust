use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{db, hash};

use crate::support;

async fn sign_in_to_be_remembered(app: &Application) -> laravel::Result<TestResponse> {
    support::add_user("ada").await?;
    Ok(app
        .post("/sign-in")
        .form([
            ("username", "ada"),
            ("password", support::PASSWORD),
            ("remember", "on"),
        ])
        .await)
}

fn let_the_session_expire(app: &Application) {
    app.travel(25.hours());
}

#[laravel::test]
async fn a_remembered_user_gets_a_new_session_once_theirs_expired(
    app: Application,
) -> laravel::Result<()> {
    let browser = sign_in_to_be_remembered(&app).await?;
    app.travel(399.days());

    let answered = support::open_home_with_copied_cookies(&app, &browser).await;

    support::assert_answered(&answered);
    support::assert_session_open(&app, &answered).await;
    Ok(())
}

#[laravel::test]
async fn remembering_ends_after_400_days(app: Application) -> laravel::Result<()> {
    let browser = sign_in_to_be_remembered(&app).await?;

    app.travel(401.days());

    support::assert_session_ended(&app, &browser).await;
    Ok(())
}

#[laravel::test]
async fn remembering_ends_at_sign_out(app: Application) -> laravel::Result<()> {
    let browser = sign_in_to_be_remembered(&app).await?;
    app.post("/sign-out").with_cookies_from(&browser).await;

    let_the_session_expire(&app);

    support::assert_session_ended(&app, &browser).await;
    Ok(())
}

#[laravel::test]
async fn remembering_ends_when_the_password_changes(app: Application) -> laravel::Result<()> {
    let browser = sign_in_to_be_remembered(&app).await?;
    let password = hash::make("Another-Horse").await?;
    db::query!("UPDATE users SET password = {password}")
        .update()
        .await?;

    let_the_session_expire(&app);

    support::assert_session_ended(&app, &browser).await;
    Ok(())
}

#[laravel::test]
async fn remembering_ends_when_the_user_is_disabled(app: Application) -> laravel::Result<()> {
    let browser = sign_in_to_be_remembered(&app).await?;
    support::disable("ada").await?;

    let_the_session_expire(&app);

    support::assert_session_ended(&app, &browser).await;
    Ok(())
}
