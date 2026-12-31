use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::support;

const WRONG: &str = "Wrong-Horse";
const HERE: [u8; 4] = [203, 0, 113, 7];
const ELSEWHERE: [u8; 4] = [203, 0, 113, 8];

async fn attempt(
    app: &Application,
    address: [u8; 4],
    username: &str,
    password: &str,
) -> TestResponse {
    app.post("/sign-in")
        .with_ip(address)
        .form([("username", username), ("password", password)])
        .await
}

async fn fail(app: &Application, times: usize) {
    for _ in 0..times {
        attempt(app, HERE, "ada", WRONG)
            .await
            .assert_invalid(&["username"])
            .assert_guest();
    }
}

#[laravel::test]
async fn an_unknown_username_and_a_wrong_password_give_the_same_reason(
    app: Application,
) -> laravel::Result<()> {
    support::add_user("ada").await?;

    for (username, password) in [("ada", WRONG), ("nobody", support::PASSWORD)] {
        support::sign_in(&app, username, password)
            .await
            .assert_redirect_back_with_errors(&["username"])
            .assert_invalid_messages(&[("username", "The username or the password is wrong.")])
            .assert_guest();
    }
    Ok(())
}

#[laravel::test]
async fn a_disabled_user_is_told_so_only_after_the_right_password(
    app: Application,
) -> laravel::Result<()> {
    support::add_user("ada").await?;
    support::disable("ada").await?;

    support::sign_in(&app, "ada", WRONG)
        .await
        .assert_invalid_messages(&[("username", "The username or the password is wrong.")]);
    support::sign_in(&app, "ada", support::PASSWORD)
        .await
        .assert_invalid_messages(&[("username", "This User is disabled.")])
        .assert_guest();
    Ok(())
}

#[laravel::test]
async fn five_failures_hold_back_one_username_from_one_address_for_a_minute(
    app: Application,
) -> laravel::Result<()> {
    support::add_user("ada").await?;
    support::add_user("grace").await?;
    fail(&app, 5).await;

    app.travel(40.seconds());
    let refused = attempt(&app, HERE, "ada", support::PASSWORD).await;

    refused.assert_too_many_requests().assert_guest();
    let seconds: u64 = refused
        .header("retry-after")
        .and_then(|seconds| seconds.parse().ok())
        .expect("the seconds to wait");
    assert!((15..=20).contains(&seconds), "{seconds}");
    attempt(&app, ELSEWHERE, "ada", support::PASSWORD)
        .await
        .assert_authenticated();
    attempt(&app, HERE, "grace", support::PASSWORD)
        .await
        .assert_authenticated();
    app.travel(21.seconds());
    attempt(&app, HERE, "ada", support::PASSWORD)
        .await
        .assert_authenticated();
    Ok(())
}

#[laravel::test]
async fn the_letter_case_of_a_username_gives_no_further_attempts(
    app: Application,
) -> laravel::Result<()> {
    support::add_user("ada").await?;
    fail(&app, 5).await;

    attempt(&app, HERE, "ADA", WRONG)
        .await
        .assert_too_many_requests();
    Ok(())
}

#[laravel::test]
async fn failures_apart_still_count_until_a_minute_without_one(
    app: Application,
) -> laravel::Result<()> {
    support::add_user("ada").await?;
    for _ in 0..5 {
        fail(&app, 1).await;
        app.travel(30.seconds());
    }

    attempt(&app, HERE, "ada", support::PASSWORD)
        .await
        .assert_too_many_requests();
    Ok(())
}

#[laravel::test]
async fn a_successful_sign_in_ends_the_row_of_failures(app: Application) -> laravel::Result<()> {
    support::add_user("ada").await?;

    for _ in 0..2 {
        fail(&app, 4).await;
        attempt(&app, HERE, "ada", support::PASSWORD)
            .await
            .assert_authenticated();
    }
    Ok(())
}
