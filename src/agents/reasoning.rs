use std::sync::Arc;

use serde_json::Value;
use strands::tools::{STRUCTURED_OUTPUT_TOOL_NAME, Tool};
use strands::{InvocationState, InvokeOptions};

use super::behaviour::{Behaviour, Opening};
use super::called_agents::Caller;
use crate::models::{Agent, ToolGrant};
use crate::providers::clients::CallsPerReply;
use crate::tools::hooks::{CheckToolInputs, Limit, LimitToolCalls, RequireToolCalls};
use crate::tools::registry;
use crate::traces::recorder::RecordToolCalls;

const REPORT_PROMPT: &str = "Given our conversation so far, please provide a report using \
                             structured output with the given tool.";

pub struct Reasoning<'a> {
    agent: &'a Agent,
    caller: &'a Caller,
}

impl<'a> Reasoning<'a> {
    pub fn new(agent: &'a Agent, caller: &'a Caller) -> Self {
        Self { agent, caller }
    }

    fn limits(&self) -> impl Iterator<Item = (String, Limit)> {
        let of_a_tool = |grant: &ToolGrant| {
            let limit = Limit {
                most: grant.max_calls,
                failures_count: false,
            };
            (grant.tool.name.clone(), limit)
        };
        let called = self.caller.called_agents(&self.agent.agent_grants);
        let of_agents = called.map(|(agent, most)| {
            let limit = Limit {
                most,
                failures_count: true,
            };
            (agent.name().to_owned(), limit)
        });
        self.agent
            .tool_grants
            .iter()
            .map(of_a_tool)
            .chain(of_agents)
    }
}

#[strands::async_trait]
impl Behaviour for Reasoning<'_> {
    fn calls_per_reply(&self) -> CallsPerReply {
        CallsPerReply::Several
    }

    fn tools(&self) -> laravel::Result<Vec<Arc<dyn Tool>>> {
        let grants = self.agent.tool_grants.iter();
        let tools = grants.map(|grant| registry::tool(&grant.tool.name));
        let called = self.caller.called_agents(&self.agent.agent_grants);
        let called = called.map(|(agent, _)| Ok(Arc::new(agent) as Arc<dyn Tool>));
        tools.chain(called).collect()
    }

    fn register_hooks(&self, conversation: &strands::Agent) {
        let grants = &self.agent.tool_grants;
        let tools = grants.iter().map(|grant| grant.tool.name.as_str());
        RecordToolCalls::new(self.caller.run_id, tools).register(conversation);
        let granted = self.limits().map(|(name, _)| name);
        let written = granted.chain([STRUCTURED_OUTPUT_TOOL_NAME.to_owned()]);
        CheckToolInputs::new(written).register(conversation);
        LimitToolCalls::new(self.limits()).register(conversation);
        RequireToolCalls::new(grants).register(conversation);
    }

    async fn opening(&self) -> laravel::Result<Opening> {
        let observation = if self.agent.needs_images {
            Some(self.caller.context.recovery.robot.observe().await?)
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
            .cancel_signal(self.caller.context.recovery.robot.cancel_signal())
            .build();
        let report = conversation.invoke_with(REPORT_PROMPT, reporting).await?;
        Ok(report.structured_output_value().cloned())
    }
}
