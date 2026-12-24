use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("graph_runs", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("recovery_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_uuid("graph_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.enumeration("status", ["running", "completed", "failed"]);
            table.text("failure_reason").nullable();
            table.jsonb("configuration");
            table.timestamp_tz("started_at");
            table.timestamp_tz("ended_at").nullable();
        })
        .await
}
