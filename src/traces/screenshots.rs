use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use laravel::str::Uuid;
use laravel::time::ToSpan;
use laravel::{db, storage, str, task};
use serde::{Deserialize, Serialize};
use serde_json::{Map, json};
use sha2::{Digest, Sha256};
use strands::types::{ContentBlock, ImageBlock, ImageSource, ToolResultContent, UnknownBlock};

use crate::gui_agent::images::{self, Replacement};
use crate::gui_agent::observation::Image;

const DISK: &str = "s3";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
#[serde(rename_all = "snake_case")]
pub enum Screenshot {
    Stored(String),
    Missing,
}

pub struct Screenshots {
    recovery_id: Uuid,
    kept: Mutex<HashMap<[u8; 32], Screenshot>>,
}

impl Screenshots {
    pub fn new(recovery_id: Uuid) -> Self {
        Self {
            recovery_id,
            kept: Mutex::default(),
        }
    }

    pub async fn keep(&self, image: &Image) -> Screenshot {
        let (recovery, id) = (self.recovery_id, str::uuid7());
        let key = format!("recoveries/{recovery}/{id}.{}", image.extension());
        let screenshot = match upload(&key, image.bytes()).await {
            Ok(()) => Screenshot::Stored(key),
            Err(error) => {
                tracing::warn!(%recovery, %error, "A screenshot can't be stored, so it is marked missing");
                Screenshot::Missing
            }
        };
        self.kept()
            .insert(digest(image.bytes()), screenshot.clone());
        screenshot
    }

    pub fn replace_images_in_message(&self, content: &mut [ContentBlock]) {
        images::replace_in_message(content, &mut |image| self.reference(image));
    }

    pub fn replace_images_in_result(&self, content: &mut [ToolResultContent]) {
        images::replace_in_result(content, &mut |image| self.reference(image));
    }

    fn reference(&self, image: &ImageBlock) -> Option<Replacement> {
        let ImageSource::Bytes(bytes) = &image.source else {
            return None;
        };
        let kept = self.kept();
        let screenshot = kept.get(&digest(bytes)).expect("a kept image");
        let shown = json!({"format": image.format, "screenshot": screenshot});
        let block = Map::from_iter([("image".to_owned(), shown)]);
        Some(Replacement::unknown(UnknownBlock::new(block)))
    }

    fn kept(&self) -> MutexGuard<'_, HashMap<[u8; 32], Screenshot>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

async fn upload(key: &str, bytes: &[u8]) -> laravel::Result<()> {
    let disk = storage::disk(DISK)?;
    task::timeout(10.seconds(), disk.put(key, bytes)).await?
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
