use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use laravel::context::Context;
use laravel::model::{create, update};
use laravel::str::Uuid;
use strands::hooks::{
    AfterToolCallEvent, BeforeToolCallEvent, Hook, MessageAddedEvent, ModelMessageEvent,
};
use strands::types::{ContentBlock, Role, ToolResultBlock, ToolResultContent, ToolResultStatus};
use strands::{Agent, BoxError};

use crate::models::{Message, Sender, ToolCall, ToolGrant};
use crate::tools::hooks::around_tool_calls;

#[derive(Clone)]
pub struct RecordMessages {
    agent_run_id: Uuid,
    next_position: Arc<AtomicI32>,
}

impl RecordMessages {
    pub fn new(agent_run_id: Uuid) -> Self {
        Self {
            agent_run_id,
            next_position: Arc::default(),
        }
    }

    pub fn register(self, agent: &Agent) {
        agent.add_hook_impl::<MessageAddedEvent<'_>>(self.clone());
        agent.add_hook_impl::<ModelMessageEvent<'_>>(self);
    }

    async fn record(&self, sender: Sender, content: &[ContentBlock]) -> Result<(), BoxError> {
        create!(Message {
            agent_run_id: self.agent_run_id,
            position: self.next_position.fetch_add(1, Ordering::Relaxed),
            sender,
            content: serde_json::to_value(content)?,
            sent_at: laravel::now(),
        })
        .await?;
        Ok(())
    }
}

#[strands::async_trait]
impl<'a> Hook<MessageAddedEvent<'a>> for RecordMessages {
    async fn handle(&self, event: &mut MessageAddedEvent<'a>) -> Result<(), BoxError> {
        let message = event.message().clone();
        match message.role {
            Role::User => self.record(Sender::Backend, &message.content).await,
            _ => Ok(()),
        }
    }
}

#[strands::async_trait]
impl<'a> Hook<ModelMessageEvent<'a>> for RecordMessages {
    async fn handle(&self, event: &mut ModelMessageEvent<'a>) -> Result<(), BoxError> {
        let content = event.message().content.clone();
        self.record(Sender::Model, &content).await
    }
}

#[derive(Clone)]
pub struct RecordToolCalls {
    agent_run_id: Uuid,
    tools: Arc<HashSet<String>>,
    running: Arc<Mutex<HashMap<String, ToolCall>>>,
    context: Context,
}

impl RecordToolCalls {
    pub fn new(agent_run_id: Uuid, grants: &[ToolGrant]) -> Self {
        let tools = grants.iter().map(|grant| grant.tool.name.clone());
        Self {
            agent_run_id,
            tools: Arc::new(tools.collect()),
            running: Arc::default(),
            context: Context::current().expect("an agent runs in Laravel's context"),
        }
    }

    pub fn register(self, agent: &Agent) {
        around_tool_calls(self, agent);
    }
}

#[strands::async_trait]
impl Hook<BeforeToolCallEvent> for RecordToolCalls {
    async fn handle(&self, event: &mut BeforeToolCallEvent) -> Result<(), BoxError> {
        let call = event.tool_use().clone();
        if !self.tools.contains(&call.name) {
            return Ok(());
        }
        let started = self.context.clone().scope(async {
            create!(ToolCall {
                agent_run_id: self.agent_run_id,
                name: call.name,
                inputs: call.input,
                started_at: laravel::now(),
            })
            .await
        });
        let started = started.await?;
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.insert(call.tool_use_id, started);
        Ok(())
    }
}

#[strands::async_trait]
impl Hook<AfterToolCallEvent> for RecordToolCalls {
    async fn handle(&self, event: &mut AfterToolCallEvent) -> Result<(), BoxError> {
        let id = &event.tool_use().tool_use_id;
        let started = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        let Some(mut call) = started else {
            return Ok(());
        };
        let output = text_of(event.result())?;
        let succeeded = event.result().status == ToolResultStatus::Success;
        let ended = self.context.clone().scope(async {
            update!(call {
                output: Some(output),
                succeeded: Some(succeeded),
                ended_at: Some(laravel::now()),
            })
            .await
        });
        ended.await?;
        Ok(())
    }
}

fn text_of(result: &ToolResultBlock) -> serde_json::Result<String> {
    let parts = result.content.iter().map(|content| match content {
        ToolResultContent::Text(text) => Ok(text.text.clone()),
        other => serde_json::to_string(other),
    });
    Ok(parts.collect::<Result<Vec<_>, _>>()?.join("\n"))
}
