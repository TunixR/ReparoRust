use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::continuation::{Approvals, names_a_task};
use crate::support;

#[laravel::test]
async fn each_report_replaces_the_one_before_and_no_success_means_not_completed(app: Application) {
    let approvals = Approvals::set_up(&app).await;
    let recovery = recover(&approvals).await;
    let reports = [
        (completed(true), "completed"),
        (completed(false), "not_completed"),
        (completed(true), "completed"),
        (json!({}), "not_completed"),
    ];
    for (body, outcome) in reports {
        report(&app, &recovery, Some(&approvals.key), &body)
            .await
            .assert_no_content();

        assert_kept(&app, &recovery, outcome).await;
    }
}

#[laravel::test]
async fn a_run_that_didnt_complete_is_told_apart_from_the_claim_and_from_an_unreported_run(
    app: Application,
) {
    let approvals = Approvals::set_up(&app).await;
    let reported = recover(&approvals).await;
    let unreported = recover(&approvals).await;

    report(&app, &reported, Some(&approvals.key), &completed(false))
        .await
        .assert_no_content();

    assert_kept(&app, &reported, "not_completed").await;
    assert_kept(&app, &unreported, "unknown").await;
}

#[laravel::test]
async fn only_the_robot_key_of_the_recovery_may_report_its_run_outcome(app: Application) {
    let approvals = Approvals::set_up(&app).await;
    let recovery = recover(&approvals).await;
    let another = support::add_robot_key(&app, "orders").await;
    let refusals = [
        (None, 401),
        (Some(""), 401),
        (Some("rpk_0000000000000000000000000000000000000000000"), 403),
        (Some(another.as_str()), 403),
    ];
    for (robot_key, status) in refusals {
        report(&app, &recovery, robot_key, &completed(true))
            .await
            .assert_status(status);

        assert_kept(&app, &recovery, "unknown").await;
    }
}

#[laravel::test]
async fn the_run_outcome_is_recorded_after_its_robot_key_is_disabled(app: Application) {
    let approvals = Approvals::set_up(&app).await;
    let recovery = recover(&approvals).await;
    support::disable_robot_keys().await;

    report(&app, &recovery, Some(&approvals.key), &completed(true))
        .await
        .assert_no_content();

    assert_kept(&app, &recovery, "completed").await;
}

#[laravel::test]
async fn a_report_on_no_recovery_is_refused(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    let refusals = [
        ("01234567-89ab-7def-8123-456789abcdef", 404),
        ("invoice-7", 422),
    ];
    for (recovery, status) in refusals {
        report(&app, recovery, Some(&key), &completed(true))
            .await
            .assert_status(status);
    }
}

#[laravel::test]
async fn a_report_reparo_cant_read_leaves_the_run_outcome_unknown(app: Application) {
    let approvals = Approvals::set_up(&app).await;
    let recovery = recover(&approvals).await;
    let unreadable = [
        (r#"{"success": "perhaps"}"#, 422),
        (r#"{"success": tr"#, 400),
    ];
    for (body, status) in unreadable {
        report_as(&app, &recovery, &approvals.key, "application/json", body)
            .await
            .assert_status(status);

        assert_kept(&app, &recovery, "unknown").await;
    }
}

#[laravel::test]
async fn a_json_report_is_read_whatever_content_type_it_names(app: Application) {
    let approvals = Approvals::set_up(&app).await;
    let recovery = recover(&approvals).await;
    let body = r#"{"success": true}"#;

    report_as(&app, &recovery, &approvals.key, "text/plain", body)
        .await
        .assert_no_content();

    assert_kept(&app, &recovery, "completed").await;
}

async fn recover(approvals: &Approvals) -> String {
    let ending = approvals.recover(&names_a_task()).await;
    let id = ending.message["id"].as_str().expect("the Recovery id");
    id.to_owned()
}

fn address(recovery: &str) -> String {
    format!("/recovery/report_result/{recovery}")
}

fn completed(success: bool) -> Value {
    json!({"success": success})
}

async fn report(
    app: &Application,
    recovery: &str,
    robot_key: Option<&str>,
    body: &Value,
) -> TestResponse {
    let mut request = app.post(address(recovery)).json(body);
    if let Some(key) = robot_key {
        request = request.header("X-ROBOT-KEY", key);
    }
    request.await
}

async fn report_as(
    app: &Application,
    recovery: &str,
    robot_key: &str,
    content_type: &str,
    body: &'static str,
) -> TestResponse {
    app.post(address(recovery))
        .header("X-ROBOT-KEY", robot_key)
        .header("content-type", content_type)
        .body(body)
        .await
}

async fn assert_kept(app: &Application, recovery: &str, run_outcome: &str) {
    let kept = json!({"id": recovery, "claimed_success": true, "run_outcome": run_outcome});
    app.assert_database_has("recoveries", kept).await;
}
