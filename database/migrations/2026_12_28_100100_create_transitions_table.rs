use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("transitions", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("source_step_id")
                .references("steps")
                .cascade_on_delete();
            table
                .foreign_uuid("target_step_id")
                .references("steps")
                .cascade_on_delete();
            table.integer("priority");
            table.jsonb("condition").nullable();
            table.timestamps_tz();

            table.unique(["source_step_id", "target_step_id"]);
            table.unique(["source_step_id", "priority"]);
        })
        .await
}
