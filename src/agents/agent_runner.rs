use std::sync::Arc;

use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::Value;
use strands::conversation_manager::{
    SlidingWindowConversationManager, SlidingWindowConversationManagerConfig,
};
use strands::tools::ToolExecutorStrategy;
use strands::types::ContentBlock;
use strands::{InvocationState, InvokeOptions};

use super::behaviour::Behaviour;
use super::deadlines::Deadlines;
use super::reasoning::Reasoning;
use crate::gui_agent::acting::Acting;
use crate::models::{Agent, AgentRun, AgentType};
use crate::providers::clients::ModelClients;
use crate::recovery::live::LiveRecovery;
use crate::tools::in_laravel::InLaravel;
use crate::traces::recorder::RecordMessages;

pub async fn run(
    agent: &Agent,
    inputs: Value,
    recovery: &Arc<LiveRecovery>,
    step_run_id: Uuid,
    deadlines: &Deadlines,
) -> laravel::Result<Option<Value>> {
    let mut agent_run = create!(AgentRun {
        recovery_id: recovery.id,
        step_run_id,
        agent_id: agent.id,
        inputs,
        started_at: laravel::now(),
    })
    .await?;
    let answered = recovery
        .robot
        .until_cancelled(deadlines.within(converse(agent, &agent_run, recovery)))
        .await;
    let closed = update!(agent_run {
        output: answered.as_ref().ok().cloned().flatten(),
        ended_at: Some(laravel::now()),
    })
    .await;
    answered.and_then(|output| closed.map(|()| output))
}

async fn converse(
    agent: &Agent,
    agent_run: &AgentRun,
    recovery: &Arc<LiveRecovery>,
) -> laravel::Result<Option<Value>> {
    let behaviour = behaviour_of(agent, agent_run.id, recovery)?;
    let mut conversation = open_conversation(agent, agent_run.id, behaviour.as_ref()).await?;
    let opening = behaviour.opening().await?;
    let mut first = vec![ContentBlock::text(fill(&opening.prompt, &agent_run.inputs))];
    if let Some(observation) = opening.observation {
        first.extend(observation.into_content());
    }
    let state = InvocationState::new();
    state.insert(Arc::clone(recovery));
    let working = InvokeOptions::builder()
        .invocation_state(state.clone())
        .cancel_signal(recovery.robot.cancel_signal())
        .build();
    conversation.invoke_with(first, working).await?;
    recovery.robot.still_wanted()?;
    behaviour.report(&mut conversation, state).await
}

fn behaviour_of<'a>(
    agent: &'a Agent,
    agent_run_id: Uuid,
    recovery: &'a Arc<LiveRecovery>,
) -> laravel::Result<Box<dyn Behaviour + 'a>> {
    Ok(match agent.r#type {
        AgentType::Reasons => Box::new(Reasoning::new(agent, agent_run_id, &recovery.robot)),
        AgentType::ActsOnUi => Box::new(Acting::new(agent, agent_run_id, Arc::clone(recovery))?),
    })
}

async fn open_conversation(
    agent: &Agent,
    agent_run_id: Uuid,
    behaviour: &dyn Behaviour,
) -> laravel::Result<strands::Agent> {
    let clients = laravel::resolve::<dyn ModelClients>().await?;
    let conversation = strands::Agent::builder()
        .model(clients.client(&agent.model, behaviour.calls_per_reply())?)
        .tools(behaviour.tools()?.into_iter().map(InLaravel::new))
        .tool_executor(ToolExecutorStrategy::Sequential)
        .conversation_manager(shortened_only_on_overflow()?)
        .printer(false)
        .build()?;
    RecordMessages::new(agent_run_id).register(&conversation);
    behaviour.register_hooks(&conversation);
    Ok(conversation)
}

fn shortened_only_on_overflow() -> laravel::Result<SlidingWindowConversationManager> {
    Ok(SlidingWindowConversationManager::new(
        SlidingWindowConversationManagerConfig {
            window_size: Some(usize::MAX),
            pin_first: Some(1),
            ..Default::default()
        },
    )?)
}

fn fill(prompt: &str, inputs: &Value) -> String {
    let mut unplaced: Vec<_> = inputs.as_object().into_iter().flatten().collect();
    let mut filled = String::new();
    let mut rest = prompt;
    while let Some((opened, after)) = rest.split_once("}}") {
        let place = opened
            .rsplit_once("{{")
            .and_then(|(before, name)| Some((before, name, inputs.get(name)?)));
        if let Some((before, name, value)) = place {
            filled.push_str(before);
            filled.push_str(&as_text(value));
            unplaced.retain(|(input, _)| *input != name);
        } else {
            filled.push_str(opened);
            filled.push_str("}}");
        }
        rest = after;
    }
    filled.push_str(rest);
    for (name, value) in unplaced {
        filled.push_str(&format!("\n{name}: {}", as_text(value)));
    }
    filled
}

fn as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}
