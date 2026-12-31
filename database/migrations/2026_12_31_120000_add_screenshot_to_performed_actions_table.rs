use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("performed_actions", |table| {
            table.jsonb("screenshot").nullable();
        })
        .await
}
