use laravel::db::Transaction;
use laravel::db::col;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agent_grants", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("agent_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_uuid("called_agent_id")
                .references("agents")
                .restrict_on_delete();
            table.integer("max_calls");
            table.timestamps_tz();

            table.unique(["agent_id", "called_agent_id"]);
            table.check("agent_grants_max_calls_check", col("max_calls").ge(1));
            table.check(
                "agent_grants_not_itself_check",
                col("called_agent_id").ne(col("agent_id")),
            );
        })
        .await
}
