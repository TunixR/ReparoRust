use std::collections::HashSet;

use strands::hooks::{BeforeToolCallEvent, Hook};
use strands::{Agent, BoxError};

use super::inputs;
use crate::models::ToolGrant;

pub struct CheckToolInputs {
    tools: HashSet<String>,
}

impl CheckToolInputs {
    pub fn new(grants: &[ToolGrant]) -> Self {
        let tools = grants.iter().map(|grant| grant.tool.name.clone());
        Self {
            tools: tools.collect(),
        }
    }

    pub fn register(self, agent: &Agent) {
        agent.add_hook_impl::<BeforeToolCallEvent>(self);
    }
}

#[strands::async_trait]
impl Hook<BeforeToolCallEvent> for CheckToolInputs {
    async fn handle(&self, event: &mut BeforeToolCallEvent) -> Result<(), BoxError> {
        if !self.tools.contains(&event.tool_use().name) {
            return Ok(());
        }
        let Some(schema) = event.tool().and_then(|tool| tool.tool_spec().input_schema) else {
            return Ok(());
        };
        match inputs::check(&schema, event.tool_use().input.clone()) {
            Ok(inputs) => event.tool_use_mut().input = inputs,
            Err(reason) => event.set_cancel(reason),
        }
        Ok(())
    }
}
