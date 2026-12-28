use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tool_calls", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("agent_run_id")
                .constrained()
                .cascade_on_delete();
            table.string("name");
            table.jsonb("inputs");
            table.text("output").nullable();
            table.boolean("succeeded").nullable();
            table.timestamp_tz("started_at");
            table.timestamp_tz("ended_at").nullable();

            table.index("agent_run_id");
        })
        .await
}
