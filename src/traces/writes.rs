use laravel::db::{self, Transaction};

pub async fn transaction<T>(
    writes: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T> + Clone,
) -> laravel::Result<T> {
    match db::transaction(writes.clone()).await {
        Err(error) if db::is_lost_connection(&error) => db::transaction(writes).await,
        done => done,
    }
}
