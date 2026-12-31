use laravel::db::Transaction;
use laravel::db::col;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.uuid("step_run_id").nullable().change();
            table
                .foreign_uuid("parent_run_id")
                .nullable()
                .references("agent_runs")
                .cascade_on_delete();
            table.check(
                "agent_runs_step_or_parent_check",
                (col("step_run_id").is_null() & !col("parent_run_id").is_null())
                    | (!col("step_run_id").is_null() & col("parent_run_id").is_null()),
            );
        })
        .await
}
