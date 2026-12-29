use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("performed_actions", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("agent_run_id")
                .constrained()
                .cascade_on_delete();
            table.string("name");
            table.jsonb("model_inputs");
            table.jsonb("robot_inputs");
            table.boolean("worked").nullable();
            table.text("observation_text").nullable();
            table.timestamp_tz("started_at");
            table.timestamp_tz("ended_at").nullable();

            table.index("agent_run_id");
        })
        .await
}
