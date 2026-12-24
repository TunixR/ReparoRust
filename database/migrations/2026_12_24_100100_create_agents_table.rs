use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agents", |table| {
            table.uuid("id").primary();
            table.string("name").unique();
            table.text("description");
            table.text("prompt");
            table.jsonb("inputs");
            table.jsonb("outputs").nullable();
            table
                .foreign_uuid("model_id")
                .constrained()
                .restrict_on_delete();
            table.timestamps_tz();
        })
        .await
}
