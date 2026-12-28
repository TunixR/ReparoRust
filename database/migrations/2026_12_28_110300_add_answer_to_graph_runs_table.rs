use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("graph_runs", |table| {
            table.jsonb("answer").nullable();
        })
        .await
}
