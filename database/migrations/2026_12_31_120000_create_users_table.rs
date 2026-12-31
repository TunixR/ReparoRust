use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.uuid("id").primary();
            table.string("username").unique();
            table.string("password");
            table.boolean("enabled").default(true);
            table.boolean("must_change_password").default(false);
            table.remember_token();
            table.timestamps_tz();
        })
        .await
}
