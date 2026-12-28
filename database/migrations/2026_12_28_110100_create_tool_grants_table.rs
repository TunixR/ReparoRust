use laravel::db::Transaction;
use laravel::db::col;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tool_grants", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("agent_id")
                .constrained()
                .cascade_on_delete();
            table.foreign_uuid("tool_id").constrained();
            table.integer("max_calls");
            table.boolean("required").default(false);
            table.timestamps_tz();

            table.unique(["agent_id", "tool_id"]);
            table.check("tool_grants_max_calls_check", col("max_calls").ge(1));
        })
        .await
}
