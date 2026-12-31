use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("user_roles", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("user_id")
                .constrained()
                .cascade_on_delete();
            table.enumeration("role", ["administrator"]);
            table.timestamps_tz();

            table.unique(["user_id", "role"]);
        })
        .await
}
