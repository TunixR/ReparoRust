use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agents", |table| {
            table.boolean("enabled").default(true);
        })
        .await
}
