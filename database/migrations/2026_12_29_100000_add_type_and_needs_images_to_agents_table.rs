use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agents", |table| {
            table
                .enumeration("type", ["reasons", "acts_on_ui"])
                .default("reasons");
            table.boolean("needs_images").default(false);
        })
        .await
}
