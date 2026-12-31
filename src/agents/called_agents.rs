use std::sync::Arc;

use laravel::str::Uuid;
use laravel::task;
use serde_json::Value;
use strands::tools::{Tool, ToolContext, ToolError, ToolStream};
use strands::types::{ContentBlock, ToolResultBlock, ToolResultContent, ToolSpec};
use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};

use super::agent_runner::{self, RunContext, RunOf};
use crate::models::{Agent, AgentGrant, AgentRun, AgentType, Message, Sender};

#[derive(Clone)]
pub struct Caller {
    pub run_id: Uuid,
    pub context: RunContext,
    pub calls: Calls,
}

#[derive(Clone)]
pub struct Calls(Arc<Semaphore>);

pub struct CalledAgent {
    agent: Arc<Agent>,
    name: String,
    caller: Caller,
}

impl Calls {
    pub fn one_at_a_time() -> Self {
        Self(Arc::new(Semaphore::new(1)))
    }

    pub async fn end(&self) {
        let _ended = self.0.acquire().await;
        self.0.close();
    }

    async fn begin(&self) -> Result<OwnedSemaphorePermit, AcquireError> {
        Arc::clone(&self.0).acquire_owned().await
    }
}

impl Caller {
    pub fn called_agents<'a>(
        &'a self,
        grants: &'a [AgentGrant],
    ) -> impl Iterator<Item = (CalledAgent, i32)> {
        grants.iter().filter_map(|grant| {
            let agent = self.context.called_agents.get(&grant.called_agent_id)?;
            let called = CalledAgent {
                agent: Arc::clone(agent),
                name: tool_name(&agent.name),
                caller: self.clone(),
            };
            Some((called, grant.max_calls))
        })
    }
}

fn tool_name(agent: &str) -> String {
    let characters = agent.chars().map(|character| {
        if character.is_ascii_alphanumeric() {
            character.to_ascii_lowercase()
        } else {
            '_'
        }
    });
    characters.collect()
}

impl Tool for CalledAgent {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.agent.description
    }

    fn tool_spec(&self) -> ToolSpec {
        ToolSpec::new(self.name(), self.description()).with_input_schema(self.agent.inputs.clone())
    }

    fn stream(&self, context: ToolContext) -> ToolStream {
        let call = context.tool_use().clone();
        let answering = run_to_its_end(Arc::clone(&self.agent), call.input, self.caller.clone());
        ToolStream::from_future(async move {
            match answering.await {
                Ok(answer) => ToolResultBlock::success(call.tool_use_id, vec![answer]).into(),
                Err(error) => ToolError::msg(error).into_outcome(call.tool_use_id),
            }
        })
    }
}

async fn run_to_its_end(
    agent: Arc<Agent>,
    inputs: Value,
    caller: Caller,
) -> laravel::Result<ToolResultContent> {
    let call = caller.calls.begin().await?;
    let running = task::spawn(async move {
        let of = RunOf::Caller(caller.run_id);
        let ran = agent_runner::run(&agent, inputs, of, &caller.context).await;
        drop(call);
        answer(&agent, ran?, &caller.context).await
    });
    running.await?
}

async fn answer(
    agent: &Agent,
    run: AgentRun,
    context: &RunContext,
) -> laravel::Result<ToolResultContent> {
    if let Some(mut output) = run.output {
        if agent.r#type == AgentType::ActsOnUi {
            output["messages"] = messages_of_the_model(run.id).await?.into();
            output["variables"] = context.recovery.variables().into();
        }
        return Ok(ToolResultContent::json(output));
    }
    let last = messages_of_the_model(run.id).await?.pop();
    let blocks: Vec<ContentBlock> = serde_json::from_value(last.unwrap_or_default())?;
    let texts: Vec<_> = blocks.iter().filter_map(ContentBlock::as_text).collect();
    Ok(ToolResultContent::text(texts.join("\n")))
}

async fn messages_of_the_model(agent_run_id: Uuid) -> laravel::Result<Vec<Value>> {
    let messages = Message::query()
        .filter(Message::agent_run_id.eq(agent_run_id) & Message::sender.eq(Sender::Model))
        .order_by(Message::position)
        .get()
        .await?;
    Ok(messages
        .into_iter()
        .map(|message| message.content)
        .collect())
}
