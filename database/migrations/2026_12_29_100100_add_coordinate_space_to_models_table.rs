use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("models", |table| {
            table
                .enumeration(
                    "coordinate_space",
                    ["screenshot_pixels", "qwen2_5_resized", "normalized_1000"],
                )
                .nullable();
        })
        .await
}
