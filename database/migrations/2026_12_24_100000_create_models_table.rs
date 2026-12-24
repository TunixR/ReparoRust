use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("models", |table| {
            table.uuid("id").primary();
            table.string("name");
            table.enumeration(
                "provider",
                ["openrouter", "openai", "vllm", "openai_compatible"],
            );
            table.text("address");
            table.string("reasoning_effort").nullable();
            table.text("api_key").nullable();
            table.decimal("input_price", 12, 6).nullable();
            table.decimal("output_price", 12, 6).nullable();
            table.timestamps_tz();
        })
        .await
}
