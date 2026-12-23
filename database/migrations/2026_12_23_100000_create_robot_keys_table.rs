use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("robot_keys", |table| {
            table.uuid("id").primary();
            table.string("name");
            table.text("description");
            table.char("digest").length(64).unique();
            table.char("last_four").length(4);
            table.boolean("enabled").default(true);
            table.timestamps_tz();
        })
        .await
}
