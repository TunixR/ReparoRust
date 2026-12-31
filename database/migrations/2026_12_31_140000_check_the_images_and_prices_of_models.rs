use laravel::db::Transaction;
use laravel::db::col;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("models", |table| {
            table.boolean("takes_images").default(false);
            table.integer("max_images").nullable().change();
        })
        .await?;
    tx.schema()
        .alter("models", |table| {
            table.check(
                "models_images_check",
                col("takes_images").eq(false) | col("max_images").is_not_null(),
            );
            let unpriced = col("input_price").is_null() & col("output_price").is_null();
            let priced = col("provider").ne("openrouter")
                & col("input_price").is_not_null()
                & col("output_price").is_not_null()
                & col("input_price").ge(0)
                & col("output_price").ge(0);
            table.check("models_prices_check", unpriced | priced);
        })
        .await
}
