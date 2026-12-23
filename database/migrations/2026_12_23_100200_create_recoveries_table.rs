use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("recoveries", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("robot_key_id")
                .constrained()
                .restrict_on_delete();
            table.text("process_name");
            table.text("platform");
            table.text("os");
            table.jsonb("variables");
            table.jsonb("ui_log");
            table.text("errored_case_id");
            table.text("errored_activity_id").nullable();
            table.text("errored_activity_name").nullable();
            table.text("errored_event_id");
            table.text("errored_event_name").nullable();
            table.text("errored_task_id").nullable();
            table.text("errored_action_type");
            table.text("errored_application").nullable();
            table.text("errored_input").nullable();
            table.text("errored_error_code");
            table.text("errored_error_description");
            table.text("process_model");
            table.jsonb("recovery_actions");
            table.text("recovery_task").nullable();
            table.boolean("claimed_success").nullable();
            table
                .enumeration("run_outcome", ["unknown", "completed", "not_completed"])
                .default("unknown");
            table.timestamps_tz();
        })
        .await
}
