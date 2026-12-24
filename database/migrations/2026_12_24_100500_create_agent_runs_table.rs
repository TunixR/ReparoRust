use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agent_runs", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("recovery_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_uuid("step_run_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_uuid("agent_id")
                .constrained()
                .restrict_on_delete();
            table.jsonb("inputs");
            table.jsonb("output").nullable();
            table.timestamp_tz("started_at");
            table.timestamp_tz("ended_at").nullable();
        })
        .await
}
