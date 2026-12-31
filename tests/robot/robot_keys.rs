use app::testing::User;
use laravel::db;
use laravel::testing::prelude::*;

use crate::continuation::{Approvals, names_a_task};
use crate::support;
use crate::support::HandOver;

#[laravel::test]
async fn an_added_robot_key_is_printed_once_and_stored_only_as_a_digest(
    app: Application,
) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;

    let random = key.strip_prefix("rpk_").expect("the key is recognisable");
    assert_eq!(random.len(), 43);
    assert!(random.chars().all(|c| c.is_ascii_alphanumeric()));
    let row = db::query!(
        "SELECT name, description, last_four, enabled, \
         to_jsonb(robot_keys)::text LIKE '%' || {random} || '%' AS holds_the_key \
         FROM robot_keys"
    )
    .select_one()
    .await?
    .expect("one Robot key");
    let name: String = row.try_get("name")?;
    let description: String = row.try_get("description")?;
    let last_four: String = row.try_get("last_four")?;
    let enabled: bool = row.try_get("enabled")?;
    let holds_the_key: bool = row.try_get("holds_the_key")?;
    assert_eq!(name, "invoices");
    assert_eq!(description, "The Robot of the invoices Process");
    assert_eq!(last_four, key[key.len() - 4..]);
    assert!(enabled);
    assert!(!holds_the_key);
    Ok(())
}

#[laravel::test]
async fn two_added_robot_keys_differ(app: Application) {
    let first = support::add_robot_key(&app, "invoices").await;
    let second = support::add_robot_key(&app, "invoices").await;

    assert_ne!(first, second);
}

#[laravel::test]
async fn an_added_robot_key_opens_the_recovery_connection(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    let backend = support::serve(&app).await;

    let hand_over = backend.connect(Some(&key)).await;

    assert!(matches!(hand_over, HandOver::Opened(_)));
}

#[laravel::test]
async fn a_robot_without_a_robot_key_is_refused_before_the_upgrade(app: Application) {
    let backend = support::serve(&app).await;

    let refusal = backend.connect(None).await;

    assert!(matches!(refusal, HandOver::Refused(403)));
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_robot_with_a_key_reparo_never_issued_is_refused(app: Application) {
    support::add_robot_key(&app, "invoices").await;
    let backend = support::serve(&app).await;

    let refusal = backend
        .connect(Some("rpk_0000000000000000000000000000000000000000000"))
        .await;

    assert!(matches!(refusal, HandOver::Refused(403)));
    assert_eq!(support::recoveries().await, 0);
}

#[laravel::test]
async fn a_robot_with_a_disabled_robot_key_is_refused(app: Application) {
    let key = support::add_robot_key(&app, "invoices").await;
    support::disable_robot_keys().await;
    let backend = support::serve(&app).await;

    let refusal = backend.connect(Some(&key)).await;

    assert!(matches!(refusal, HandOver::Refused(403)));
    assert_eq!(support::recoveries().await, 0);
}

async fn add_administrator(app: &Application) -> laravel::Result<User> {
    app.command_args(["administrator:add", "ada"])
        .expects_password("Password", "Correct-Horse")
        .await
        .assert_successful();
    User::query().first_or_fail().await
}

async fn robot_key_page() -> laravel::Result<String> {
    let id = db::query!("SELECT id::text FROM robot_keys")
        .scalar::<String>()
        .await?
        .expect("a Robot key");
    Ok(format!("/robot-keys/{id}"))
}

#[laravel::test]
async fn disabling_and_enabling_a_robot_key_take_effect_at_the_next_connection(
    app: Application,
) -> laravel::Result<()> {
    let administrator = add_administrator(&app).await?;
    let key = support::add_robot_key(&app, "invoices").await;
    let page = robot_key_page().await?;
    let backend = support::serve(&app).await;

    app.post(format!("{page}/disable"))
        .acting_as(&administrator)
        .await;
    let while_disabled = backend.connect(Some(&key)).await;
    app.post(format!("{page}/enable"))
        .acting_as(&administrator)
        .await;
    let once_enabled = backend.connect(Some(&key)).await;

    assert!(matches!(while_disabled, HandOver::Refused(403)));
    assert!(matches!(once_enabled, HandOver::Opened(_)));
    Ok(())
}

#[laravel::test]
async fn a_robot_key_a_run_was_handed_over_with_is_kept(app: Application) -> laravel::Result<()> {
    let administrator = add_administrator(&app).await?;
    let approvals = Approvals::set_up(&app).await;
    approvals.recover(&names_a_task()).await;

    let refusal = app
        .delete(robot_key_page().await?)
        .from("/robot-keys")
        .acting_as(&administrator)
        .await;

    refusal
        .assert_redirect_back_with_errors(&["robot_key"])
        .assert_invalid_messages(&[(
            "robot_key",
            "A run was handed over with this Robot key, so it can only be disabled.",
        )]);
    assert_eq!(support::recoveries().await, 1);
    app.assert_database_count("robot_keys", 1).await;
    Ok(())
}
