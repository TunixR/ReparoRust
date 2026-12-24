use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("steps", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("graph_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_uuid("agent_id")
                .constrained()
                .restrict_on_delete();
            table.string("name");
            table.boolean("is_first").default(false);
            table.timestamps_tz();

            table.unique(["graph_id", "name"]);
        })
        .await?;

    tx.query("CREATE UNIQUE INDEX steps_one_first_step_unique ON steps (graph_id) WHERE is_first")
        .statement()
        .await?;

    Ok(())
}
