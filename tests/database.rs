use laravel::db;
use laravel::testing::prelude::*;

// The tables have fixed names, so this passes a second time only if the first run was rolled back.
#[laravel::test]
async fn a_row_that_points_at_nothing_is_refused(_app: Application) -> laravel::Result<()> {
    db::query!("CREATE TABLE example_parents (id bigint PRIMARY KEY)")
        .statement()
        .await?;
    db::query!("CREATE TABLE example_children (parent_id bigint REFERENCES example_parents)")
        .statement()
        .await?;

    let refusal = db::query!("INSERT INTO example_children (parent_id) VALUES (1)")
        .statement()
        .await
        .expect_err("no parent has this id");

    assert!(db::is_foreign_key_violation(&refusal), "{refusal}");
    Ok(())
}
