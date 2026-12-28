use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tools", |table| {
            table.uuid("id").primary();
            table.string("name").unique();
            table.text("description");
            table.enumeration("role", ["names_the_continuation"]);
            table.timestamp_tz("gone_at").nullable();
            table.timestamps_tz();
        })
        .await
}
