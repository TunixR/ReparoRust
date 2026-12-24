use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("messages", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("agent_run_id")
                .constrained()
                .cascade_on_delete();
            table.integer("position");
            table.enumeration("sender", ["backend", "model"]);
            table.jsonb("content");
            table.timestamp_tz("sent_at");

            table.unique(["agent_run_id", "position"]);
        })
        .await
}
