use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use laravel::OrAbort;
use laravel::model::create;
use sha2::{Digest, Sha256};

use crate::models::RobotKey;

const PREFIX: &str = "rpk_";
const RANDOM_CHARACTERS_FOR_32_BYTES: usize = 43;

pub struct IssuedRobotKey {
    pub robot_key: RobotKey,
    pub plaintext: String,
}

pub async fn issue(name: &str, description: &str) -> laravel::Result<IssuedRobotKey> {
    let plaintext = format!(
        "{PREFIX}{}",
        laravel::str::random(RANDOM_CHARACTERS_FOR_32_BYTES)
    );
    let last_four = plaintext[plaintext.len() - 4..].to_owned();
    let robot_key = create!(RobotKey {
        name,
        description,
        digest: digest(&plaintext),
        last_four,
    })
    .await?;
    Ok(IssuedRobotKey {
        robot_key,
        plaintext,
    })
}

fn digest(plaintext: &str) -> String {
    hex::encode(Sha256::digest(plaintext.as_bytes()))
}

async fn known(parts: &Parts, status_without_key: u16) -> laravel::Result<RobotKey> {
    let presented = parts
        .headers
        .get("x-robot-key")
        .and_then(|value| value.to_str().ok())
        .filter(|key| !key.is_empty())
        .or_abort(status_without_key)?;
    RobotKey::first_where(RobotKey::digest.eq(digest(presented)))
        .await?
        .or_abort(403)
}

pub struct Robot(pub RobotKey);

impl<S: Send + Sync> FromRequestParts<S> for Robot {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> laravel::Result<Self> {
        let robot_key = known(parts, 403).await?;
        laravel::abort_unless(robot_key.enabled, 403)?;
        Ok(Self(robot_key))
    }
}

pub struct RobotEvenIfDisabled(pub RobotKey);

impl<S: Send + Sync> FromRequestParts<S> for RobotEvenIfDisabled {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> laravel::Result<Self> {
        known(parts, 401).await.map(Self)
    }
}
