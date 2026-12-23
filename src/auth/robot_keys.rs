use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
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

pub struct Robot(pub RobotKey);

impl<S: Send + Sync> FromRequestParts<S> for Robot {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let presented = parts
            .headers
            .get("x-robot-key")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| StatusCode::FORBIDDEN.into_response())?;
        let found = RobotKey::first_where(
            RobotKey::digest.eq(digest(presented)) & RobotKey::enabled.eq(true),
        )
        .await
        .map_err(|error| {
            laravel::report(error);
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        })?;
        found
            .map(Robot)
            .ok_or_else(|| StatusCode::FORBIDDEN.into_response())
    }
}
