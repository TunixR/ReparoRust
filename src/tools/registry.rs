use laravel::model::{row, update};
use laravel::{Error, db};
use serde_json::Value;

use super::set_continuation;
use crate::models::{Agent, Tool, ToolGrant, ToolRole};
use crate::recovery::live::LiveRecovery;

pub struct RegisteredTool {
    pub name: &'static str,
    pub description: &'static str,
    pub role: ToolRole,
    pub input_schema: fn() -> Value,
    pub run: fn(Value, &LiveRecovery) -> Result<String, String>,
}

static TOOLS: [RegisteredTool; 1] = [set_continuation::TOOL];

pub fn granted(agent: &Agent, grant: &ToolGrant) -> laravel::Result<&'static RegisteredTool> {
    let name = &grant.tool.name;
    TOOLS.iter().find(|tool| tool.name == name).ok_or_else(|| {
        Error::msg(format!(
            "The agent `{}` may call `{name}`, a tool that Reparo no longer has",
            agent.name
        ))
    })
}

pub async fn mirror() -> laravel::Result<()> {
    let tools = TOOLS.iter().map(|tool| {
        row!(Tool {
            name: tool.name,
            description: tool.description,
            role: tool.role,
            gone_at: None,
        })
    });
    let names = TOOLS.iter().map(|tool| tool.name);
    db::transaction(async |_| {
        Tool::upsert(
            tools,
            [Tool::name],
            (Tool::description, Tool::role, Tool::gone_at),
        )
        .await?;
        update!(
            Tool::query().filter(Tool::name.is_not_in(names) & Tool::gone_at.is_null()) {
                gone_at: Some(laravel::now()),
            }
        )
        .await?;
        Ok(())
    })
    .await
}
