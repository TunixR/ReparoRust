use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("step_runs", |table| {
            table.jsonb("condition").nullable();
        })
        .await
}
