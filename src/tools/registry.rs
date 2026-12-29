use std::sync::{Arc, LazyLock};

use laravel::model::{row, update};
use laravel::{Error, db};
use strands::tools::Tool;

use super::set_continuation::SetContinuation;
use crate::models;

static TOOLS: LazyLock<[Arc<dyn Tool>; 1]> = LazyLock::new(|| [Arc::new(SetContinuation)]);

pub fn tool(name: &str) -> laravel::Result<Arc<dyn Tool>> {
    TOOLS
        .iter()
        .find(|tool| tool.name() == name)
        .cloned()
        .ok_or_else(|| Error::msg(format!("Reparo has no tool `{name}`")))
}

pub async fn mirror() -> laravel::Result<()> {
    let tools = TOOLS.iter().map(|tool| {
        row!(models::Tool {
            name: tool.name(),
            description: tool.description(),
            gone_at: None,
        })
    });
    let names = TOOLS.iter().map(|tool| tool.name());
    db::transaction(async |_| {
        models::Tool::upsert(
            tools,
            [models::Tool::name],
            (models::Tool::description, models::Tool::gone_at),
        )
        .await?;
        update!(
            models::Tool::query()
                .filter(models::Tool::name.is_not_in(names) & models::Tool::gone_at.is_null()) {
                gone_at: Some(laravel::now()),
            }
        )
        .await?;
        Ok(())
    })
    .await
}
