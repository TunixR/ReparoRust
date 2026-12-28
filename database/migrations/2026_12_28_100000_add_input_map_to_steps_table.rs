use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("steps", |table| {
            table.jsonb("input_map").default("{}");
        })
        .await
}
