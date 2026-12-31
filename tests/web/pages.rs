use app::testing::User;
use laravel::auth::{Authenticate, Authenticated};
use laravel::inertia::{self, Page, props};
use laravel::testing::prelude::*;

use crate::support;

async fn nested(_: Authenticated<User>) -> Page {
    inertia::render(
        "Nested/Data",
        props! {
            recovery => json!({
                "claimed_success": false,
                "failure_reason": null,
                "steps": [{ "name": "Gateway" }, { "name": "<script>Repair</script>" }],
            }),
        },
    )
}

fn app_with_nested_data() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/nested", nested).middleware(Authenticate);
            });
        })
        .create()
}

#[laravel::test(app = app_with_nested_data)]
async fn a_page_without_a_file_of_its_own_shows_its_data_as_a_tree(
    app: Application,
) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    let page = app.get("/nested").with_cookies_from(&browser).await;

    page.assert_ok()
        .assert_see_text_in_order(&[
            "recovery",
            "claimed_success",
            "false",
            "failure_reason",
            "none",
            "steps",
            "name",
            "Gateway",
            "name",
            "<script>Repair</script>",
        ])
        .assert_dont_see_html("<script>Repair")
        .assert_inertia()
        .component("Nested/Data")
        .equals("recovery.steps.0.name", "Gateway");
    Ok(())
}

#[laravel::test]
async fn the_sign_in_page_says_why_a_sign_in_was_refused(app: Application) {
    app.get("/sign-in")
        .await
        .assert_ok()
        .assert_see_html(r#"action="/sign-in""#)
        .assert_inertia()
        .component("SignIn");

    app.post("/sign-in")
        .from("/sign-in")
        .form([("username", "nobody"), ("password", "Wrong-Horse")])
        .follow_redirects()
        .await
        .assert_see_text("The username or the password is wrong.");
}

#[laravel::test]
async fn a_missing_page_is_shown_as_an_error_with_a_way_to_sign_out(
    app: Application,
) -> laravel::Result<()> {
    let browser = support::sign_in_user(&app, "ada").await?;

    app.get("/no-such-page")
        .with_cookies_from(&browser)
        .await
        .assert_not_found()
        .assert_see_html(r#"action="/sign-out""#)
        .assert_inertia()
        .component("Error")
        .equals("error.status", 404);
    Ok(())
}
