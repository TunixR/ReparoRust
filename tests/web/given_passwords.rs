use laravel::auth::Authenticate;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::support;

const CHANGE_PAGE: &str = "/account/password";

async fn sign_in_with_a_given_password(app: &Application) -> laravel::Result<TestResponse> {
    support::add_user("ada").await?;
    support::flag_to_change_password("ada").await?;
    Ok(support::sign_in(app, "ada", support::PASSWORD).await)
}

fn app_with_a_page_added_later() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .get("/added-later", async || "reached")
                    .middleware(Authenticate);
            });
        })
        .create()
}

#[laravel::test(app = app_with_a_page_added_later)]
async fn a_given_password_leads_every_page_to_the_change_page(
    app: Application,
) -> laravel::Result<()> {
    let browser = sign_in_with_a_given_password(&app).await?;

    for page in ["/", "/account", "/no-such-page", "/added-later"] {
        app.get(page)
            .with_cookies_from(&browser)
            .await
            .assert_redirect_to(CHANGE_PAGE);
    }
    app.get("/account")
        .with_cookies_from(&browser)
        .header("accept", "application/json")
        .await
        .assert_forbidden();
    app.get(CHANGE_PAGE)
        .with_cookies_from(&browser)
        .await
        .assert_ok()
        .assert_inertia()
        .component("ChangePassword");
    Ok(())
}

#[laravel::test]
async fn a_given_password_holds_back_every_action(app: Application) -> laravel::Result<()> {
    let browser = sign_in_with_a_given_password(&app).await?;

    app.delete("/account")
        .with_cookies_from(&browser)
        .await
        .assert_redirect_to(CHANGE_PAGE);

    app.assert_database_count("users", 1).await;
    Ok(())
}

#[laravel::test]
async fn a_user_with_a_given_password_may_sign_out(app: Application) -> laravel::Result<()> {
    let browser = sign_in_with_a_given_password(&app).await?;

    app.post("/sign-out")
        .with_cookies_from(&browser)
        .await
        .assert_redirect_to("/sign-in");

    support::assert_session_ended(&app, &browser).await;
    Ok(())
}

#[laravel::test]
async fn another_password_opens_the_other_pages(app: Application) -> laravel::Result<()> {
    let browser = sign_in_with_a_given_password(&app).await?;

    let changed =
        support::change_password(&app, &browser, support::PASSWORD, "Another-Horse").await;
    app.get("/account")
        .with_cookies_from(&changed)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Account");
    Ok(())
}
