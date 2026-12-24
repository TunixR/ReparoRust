use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use laravel::model::create;
use laravel::str::Uuid;
use strands::Agent;
use strands::hooks::{MessageAddedEvent, ModelMessageEvent};
use strands::types::{ContentBlock, Role};

use crate::models::{Message, Sender};

struct Conversation {
    agent_run_id: Uuid,
    next_position: AtomicI32,
}

impl Conversation {
    async fn record(&self, sender: Sender, content: Vec<ContentBlock>) -> strands::Result<()> {
        create!(Message {
            agent_run_id: self.agent_run_id,
            position: self.next_position.fetch_add(1, Ordering::Relaxed),
            sender,
            content: serde_json::to_value(content)?,
            sent_at: laravel::now(),
        })
        .await
        .map_err(strands::Error::other)?;
        Ok(())
    }
}

pub fn record_messages(agent: &Agent, agent_run_id: Uuid) {
    let from_backend = Arc::new(Conversation {
        agent_run_id,
        next_position: AtomicI32::new(0),
    });
    let from_model = Arc::clone(&from_backend);
    agent.add_async_hook::<MessageAddedEvent>(move |event: &mut MessageAddedEvent| {
        let conversation = Arc::clone(&from_backend);
        let message = event.message().clone();
        Box::pin(async move {
            if message.role == Role::User {
                conversation
                    .record(Sender::Backend, message.content)
                    .await?;
            }
            Ok::<(), strands::Error>(())
        })
    });
    agent.add_async_hook::<ModelMessageEvent>(move |event: &mut ModelMessageEvent| {
        let conversation = Arc::clone(&from_model);
        let content = event.message().content.clone();
        Box::pin(async move { conversation.record(Sender::Model, content).await })
    });
}
