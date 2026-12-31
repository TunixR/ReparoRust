use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::support;

async fn sign_in_administrator(app: &Application) -> TestResponse {
    support::add_administrator(app, "ada").await;
    support::sign_in(app, "ada", support::PASSWORD).await
}

async fn issue(app: &Application, browser: &TestResponse, name: &str) -> TestResponse {
    app.post("/robot-keys")
        .with_cookies_from(browser)
        .form([
            ("name", name),
            ("description", "The Robot of the invoices Process"),
        ])
        .await
}

async fn list(app: &Application, browser: &TestResponse) -> TestResponse {
    let page = app.get("/robot-keys").with_cookies_from(browser).await;
    page.assert_ok().assert_inertia().component("RobotKeys");
    page
}

fn newest(page: &TestResponse) -> String {
    page.assert_inertia()
        .prop("robot_keys.0.id")
        .and_then(|id| id.as_str())
        .expect("a Robot key's id")
        .to_owned()
}

#[laravel::test]
async fn an_issued_robot_key_is_shown_in_full_only_in_the_answer(
    app: Application,
) -> laravel::Result<()> {
    let administrator = sign_in_administrator(&app).await;
    let user = support::sign_in_user(&app, "grace").await?;

    let issued = issue(&app, &administrator, "invoices").await;

    issued.assert_ok().assert_inertia().component("RobotKeys");
    let robot_key = issued.assert_inertia().page().flash["robot_key"]
        .as_str()
        .expect("the Robot key in full")
        .to_owned();
    assert!(robot_key.starts_with("rpk_"));
    issued.assert_see_text_in_order(&[robot_key.as_str(), "invoices"]);
    for browser in [&administrator, &user] {
        list(&app, browser)
            .await
            .assert_dont_see(&robot_key)
            .assert_inertia()
            .has_count("robot_keys", 1)
            .first("robot_keys", |listed| {
                listed
                    .has("id")
                    .equals("name", "invoices")
                    .equals("description", "The Robot of the invoices Process")
                    .equals("last_four", &robot_key[robot_key.len() - 4..])
                    .equals("enabled", true)
                    .has("created_at")
                    .has("updated_at")
            });
    }
    Ok(())
}

#[laravel::test]
async fn a_robot_key_without_a_name_and_a_description_is_refused(app: Application) {
    let administrator = sign_in_administrator(&app).await;
    let too_long = "n".repeat(256);

    for (name, description, refused) in [
        ("", "", vec!["name", "description"]),
        (too_long.as_str(), "The Robot", vec!["name"]),
    ] {
        app.post("/robot-keys")
            .from("/robot-keys")
            .with_cookies_from(&administrator)
            .form([("name", name), ("description", description)])
            .await
            .assert_redirect_back_with_errors(&refused);
    }

    list(&app, &administrator)
        .await
        .assert_inertia()
        .has_count("robot_keys", 0);
}

#[laravel::test]
async fn a_disabled_robot_key_stays_disabled_until_it_is_enabled(app: Application) {
    let administrator = sign_in_administrator(&app).await;
    let key = issue(&app, &administrator, "invoices").await;
    let id = newest(&key);

    for (action, enabled) in [
        ("disable", false),
        ("disable", false),
        ("enable", true),
        ("enable", true),
    ] {
        app.post(format!("/robot-keys/{id}/{action}"))
            .with_cookies_from(&administrator)
            .await
            .assert_redirect_to("/robot-keys");

        list(&app, &administrator)
            .await
            .assert_inertia()
            .equals("robot_keys.0.enabled", enabled);
    }
}

#[laravel::test]
async fn deleting_a_robot_key_leaves_the_others(app: Application) {
    let administrator = sign_in_administrator(&app).await;
    issue(&app, &administrator, "invoices").await;
    let orders = issue(&app, &administrator, "orders").await;

    app.delete(format!("/robot-keys/{}", newest(&orders)))
        .with_cookies_from(&administrator)
        .await
        .assert_redirect_to("/robot-keys");

    list(&app, &administrator)
        .await
        .assert_inertia()
        .has_count("robot_keys", 1)
        .equals("robot_keys.0.name", "invoices");
}

#[laravel::test]
async fn only_an_administrator_manages_robot_keys(app: Application) -> laravel::Result<()> {
    let administrator = sign_in_administrator(&app).await;
    let user = support::sign_in_user(&app, "grace").await?;
    let key = issue(&app, &administrator, "invoices").await;
    let key = format!("/robot-keys/{}", newest(&key));

    for refused in [
        app.post("/robot-keys"),
        app.post(format!("{key}/disable")),
        app.post(format!("{key}/enable")),
        app.delete(&key),
    ] {
        refused.with_cookies_from(&user).await.assert_forbidden();
    }

    list(&app, &user)
        .await
        .assert_inertia()
        .has_count("robot_keys", 1)
        .equals("robot_keys.0.enabled", true);
    Ok(())
}
