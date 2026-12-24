use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("step_runs", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("graph_run_id")
                .constrained()
                .cascade_on_delete();
            table.integer("position");
            table.string("step_name");
            table.enumeration("status", ["running", "completed", "failed"]);
            table.text("error").nullable();
            table.timestamp_tz("started_at");
            table.timestamp_tz("ended_at").nullable();

            table.unique(["graph_run_id", "position"]);
        })
        .await
}
