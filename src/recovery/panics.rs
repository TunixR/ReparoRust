use std::any::Any;
use std::panic::AssertUnwindSafe;

use futures_util::FutureExt;
use laravel::Error;

pub async fn caught<T>(work: impl Future<Output = T>) -> laravel::Result<T> {
    let done = AssertUnwindSafe(work).catch_unwind().await;
    done.map_err(|panic| Error::msg(message_of(&*panic)))
}

pub fn message_of(panic: &(dyn Any + Send)) -> String {
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied());
    match message {
        Some(message) => format!("Reparo panicked: {message}"),
        None => "Reparo panicked".into(),
    }
}
