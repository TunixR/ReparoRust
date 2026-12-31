use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("recoveries", |table| {
            table.text("ended_by_robot").nullable();
        })
        .await
}
