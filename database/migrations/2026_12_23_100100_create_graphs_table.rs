use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("graphs", |table| {
            table.uuid("id").primary();
            table.string("name").unique();
            table.text("description");
            table.boolean("enabled").default(false);
            table.boolean("is_recovery_graph").default(false);
            table.integer("max_steps").nullable();
            table.double("run_timeout_seconds").nullable();
            table.double("step_timeout_seconds").nullable();
            table.timestamps_tz();

            table.check(
                "graphs_max_steps_check",
                col("max_steps").ge(1) & col("max_steps").le(100),
            );
            table.check("graphs_run_timeout_check", col("run_timeout_seconds").gt(0));
            table.check("graphs_step_timeout_check", col("step_timeout_seconds").gt(0));
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX graphs_one_recovery_graph_unique ON graphs (is_recovery_graph) WHERE is_recovery_graph",
    )
    .statement()
    .await?;

    Ok(())
}
