use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{db, hash};

pub const PASSWORD: &str = "Correct-Horse";

pub async fn add_administrator(app: &Application, username: &str) {
    app.command_args(["administrator:add", username])
        .expects_password("Password", PASSWORD)
        .await
        .assert_successful();
}

pub async fn add_user(username: &str) -> laravel::Result<()> {
    let password = hash::make(PASSWORD).await?;
    db::query!(
        "INSERT INTO users (id, username, password) \
         VALUES (gen_random_uuid(), {username}, {password})"
    )
    .insert()
    .await?;
    Ok(())
}

pub async fn disable(username: &str) -> laravel::Result<()> {
    db::query!("UPDATE users SET enabled = false WHERE username = {username}")
        .update()
        .await?;
    Ok(())
}

pub async fn sign_in(app: &Application, username: &str, password: &str) -> TestResponse {
    app.post("/sign-in")
        .from("/sign-in")
        .form([("username", username), ("password", password)])
        .await
}

pub async fn sign_in_user(app: &Application, username: &str) -> laravel::Result<TestResponse> {
    add_user(username).await?;
    Ok(sign_in(app, username, PASSWORD).await)
}

pub async fn open_home_with_copied_cookies(
    app: &Application,
    browser: &TestResponse,
) -> TestResponse {
    let session = app.config().session.cookie.clone();
    let mut request = app.get("/");
    for name in [session.as_str(), "remember_web"] {
        if let Some(value) = browser.cookie(name) {
            request = request.cookie(name, value);
        }
    }
    request.await
}

pub fn assert_answered(response: &TestResponse) {
    response.assert_ok().assert_inertia().component("Home");
}

pub async fn assert_session_open(app: &Application, browser: &TestResponse) {
    assert_answered(&open_home_with_copied_cookies(app, browser).await);
}

pub async fn assert_session_ended(app: &Application, browser: &TestResponse) {
    assert_sent_to_sign_in(&open_home_with_copied_cookies(app, browser).await);
}

pub fn assert_sent_to_sign_in(response: &TestResponse) {
    response.assert_redirect_to("/sign-in");
}

pub async fn flag_to_change_password(username: &str) -> laravel::Result<()> {
    db::query!("UPDATE users SET must_change_password = true WHERE username = {username}")
        .update()
        .await?;
    Ok(())
}

pub async fn change_password(
    app: &Application,
    browser: &TestResponse,
    current: &str,
    new: &str,
) -> TestResponse {
    app.put("/account/password")
        .with_cookies_from(browser)
        .from("/account/password")
        .form([("current_password", current), ("password", new)])
        .await
}
