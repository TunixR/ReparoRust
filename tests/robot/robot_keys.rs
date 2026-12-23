use crate::support;

use crate::support::HandOver;
use laravel::db;
use laravel::testing::prelude::*;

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
async fn a_robot_with_a_disabled_robot_key_is_refused(app: Application) -> laravel::Result<()> {
    let key = support::add_robot_key(&app, "invoices").await;
    db::query!("UPDATE robot_keys SET enabled = false")
        .statement()
        .await?;
    let backend = support::serve(&app).await;

    let refusal = backend.connect(Some(&key)).await;

    assert!(matches!(refusal, HandOver::Refused(403)));
    assert_eq!(support::recoveries().await, 0);
    Ok(())
}
