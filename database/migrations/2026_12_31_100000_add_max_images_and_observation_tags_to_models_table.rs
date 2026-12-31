use laravel::db::Transaction;
use laravel::db::col;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("models", |table| {
            table.integer("max_images").default(5);
            table.boolean("observation_tags").default(false);
            table.check("models_max_images_check", col("max_images").ge(1));
        })
        .await
}
