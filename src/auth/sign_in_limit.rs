use std::time::Duration;

use laravel::cache;
use laravel::time::ZonedDateTime;

const ATTEMPTS: i64 = 5;
const HOLD: Duration = Duration::from_secs(60);

pub struct SignInLimit {
    attempts_key: String,
    held_until_key: String,
}

impl SignInLimit {
    pub fn new(username: &str, network: &str) -> Self {
        let source = format!("{}|{network}", username.to_lowercase());
        Self {
            attempts_key: format!("sign-in:attempts:{source}"),
            held_until_key: format!("sign-in:held-until:{source}"),
        }
    }

    pub async fn attempt(&self) -> laravel::Result<()> {
        let attempts = cache::increment_or_add(&self.attempts_key, 1, HOLD).await?;
        if attempts > ATTEMPTS {
            return Err(self.refusal().await?);
        }
        cache::touch(&self.attempts_key, HOLD).await?;
        cache::put(&self.held_until_key, laravel::now() + HOLD, HOLD).await
    }

    pub async fn clear(&self) -> laravel::Result<()> {
        cache::forget(&self.attempts_key).await?;
        Ok(())
    }

    async fn refusal(&self) -> laravel::Result<laravel::Error> {
        let held_until: Option<ZonedDateTime> = cache::get(&self.held_until_key).await?;
        let seconds = held_until.map_or(HOLD.as_secs_f64(), |until| {
            until.duration_since(&laravel::now()).as_secs_f64()
        });
        Ok(laravel::abort(429).with_header("retry-after", format!("{:.0}", seconds.ceil())))
    }
}
