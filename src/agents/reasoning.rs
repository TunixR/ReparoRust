use std::sync::Arc;

use laravel::str::Uuid;
use serde_json::Value;
use strands::tools::Tool;
use strands::{InvocationState, InvokeOptions};

use super::behaviour::{Behaviour, Opening};
use crate::models::Agent;
use crate::providers::clients::CallsPerReply;
use crate::recovery::live::LiveRecovery;
use crate::tools::hooks::{CheckToolInputs, LimitToolCalls, RequireToolCalls};
use crate::tools::registry;
use crate::traces::recorder::RecordToolCalls;

const REPORT_PROMPT: &str = "Given our conversation so far, please provide a report using \
                             structured output with the given tool.";

pub struct Reasoning<'a> {
    agent: &'a Agent,
    agent_run_id: Uuid,
    recovery: &'a LiveRecovery,
}

impl<'a> Reasoning<'a> {
    pub fn new(agent: &'a Agent, agent_run_id: Uuid, recovery: &'a LiveRecovery) -> Self {
        Self {
            agent,
            agent_run_id,
            recovery,
        }
    }
}

#[strands::async_trait]
impl Behaviour for Reasoning<'_> {
    fn calls_per_reply(&self) -> CallsPerReply {
        CallsPerReply::Several
    }

    fn tools(&self) -> laravel::Result<Vec<Arc<dyn Tool>>> {
        let grants = self.agent.tool_grants.iter();
        grants
            .map(|grant| registry::tool(&grant.tool.name))
            .collect()
    }

    fn register_hooks(&self, conversation: &strands::Agent) {
        let grants = &self.agent.tool_grants;
        let tools = || grants.iter().map(|grant| grant.tool.name.as_str());
        RecordToolCalls::new(self.agent_run_id, tools(), &self.recovery.screenshots)
            .register(conversation);
        CheckToolInputs::new(tools()).register(conversation);
        LimitToolCalls::new(grants).register(conversation);
        RequireToolCalls::new(grants).register(conversation);
    }

    async fn opening(&self) -> laravel::Result<Opening> {
        let observation = if self.agent.needs_images {
            let (observation, _) = self.recovery.observe().await?;
            Some(observation)
        } else {
            None
        };
        Ok(Opening {
            prompt: self.agent.prompt.clone(),
            observation,
        })
    }

    async fn report(
        &self,
        conversation: &mut strands::Agent,
        state: InvocationState,
    ) -> laravel::Result<Option<Value>> {
        let Some(outputs) = &self.agent.outputs else {
            return Ok(None);
        };
        let reporting = InvokeOptions::builder()
            .invocation_state(state)
            .structured_output_schema_json(outputs.clone())
            .cancel_signal(self.recovery.robot.cancel_signal())
            .build();
        let report = conversation.invoke_with(REPORT_PROMPT, reporting).await?;
        Ok(report.structured_output_value().cloned())
    }
}
