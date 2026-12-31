use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.big_integer("input_tokens").nullable();
            table.big_integer("cached_input_tokens").nullable();
            table.big_integer("output_tokens").nullable();
            table.decimal("input_price", 12, 6).nullable();
            table.decimal("cached_input_price", 12, 6).nullable();
            table.decimal("output_price", 12, 6).nullable();
            table.decimal("cost", 20, 12).nullable();
        })
        .await
}
