use std::sync::Arc;

use laravel::model::{create, update};
use laravel::str::Uuid;
use laravel::task;
use serde_json::Value;
use strands::conversation_manager::{
    SlidingWindowConversationManager, SlidingWindowConversationManagerConfig,
};
use strands::models::streaming::Usage;
use strands::tools::ToolExecutorStrategy;
use strands::types::ContentBlock;
use strands::{InvocationState, InvokeOptions};

use super::behaviour::Behaviour;
use super::deadlines::Deadlines;
use super::reasoning::Reasoning;
use crate::gui_agent::acting::Acting;
use crate::models::{Agent, AgentRun, AgentType};
use crate::providers::clients::ModelClients;
use crate::providers::prices;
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
    let ((answered, usage), prices) = task::join!(
        answer(agent, &agent_run, recovery, deadlines),
        prices::current(&agent.model),
    );
    let closed = update!(agent_run {
        output: answered.as_ref().ok().cloned().flatten(),
        input_tokens: Some(as_bigint(usage.input_tokens)),
        cached_input_tokens: Some(as_bigint(prices::cached_tokens(&usage))),
        output_tokens: Some(as_bigint(usage.output_tokens)),
        cost: prices.as_ref().map(|prices| prices.cost_of(&usage)),
        input_price: prices.as_ref().map(|prices| prices.input.clone()),
        cached_input_price: prices.as_ref().map(|prices| prices.cached_input.clone()),
        output_price: prices.map(|prices| prices.output),
        ended_at: Some(laravel::now()),
    })
    .await;
    answered.and_then(|output| closed.map(|()| output))
}

fn as_bigint(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

async fn answer(
    agent: &Agent,
    agent_run: &AgentRun,
    recovery: &Arc<LiveRecovery>,
    deadlines: &Deadlines,
) -> (laravel::Result<Option<Value>>, Usage) {
    let (behaviour, mut conversation) = match open_conversation(agent, agent_run.id, recovery).await
    {
        Ok(opened) => opened,
        Err(error) => return (Err(error), Usage::default()),
    };
    let conversing = converse(&mut conversation, behaviour.as_ref(), agent_run, recovery);
    let answered = recovery
        .robot
        .until_cancelled(deadlines.within(conversing))
        .await;
    (answered, conversation.metrics().accumulated_usage)
}

async fn converse(
    conversation: &mut strands::Agent,
    behaviour: &dyn Behaviour,
    agent_run: &AgentRun,
    recovery: &Arc<LiveRecovery>,
) -> laravel::Result<Option<Value>> {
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
    behaviour.report(conversation, state).await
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

async fn open_conversation<'a>(
    agent: &'a Agent,
    agent_run_id: Uuid,
    recovery: &'a Arc<LiveRecovery>,
) -> laravel::Result<(Box<dyn Behaviour + 'a>, strands::Agent)> {
    let behaviour = behaviour_of(agent, agent_run_id, recovery)?;
    let clients = laravel::resolve::<dyn ModelClients>().await?;
    let robot = &recovery.robot;
    let tools = behaviour.tools()?.into_iter();
    let tools = tools.map(|tool| InLaravel::new(tool, robot.clone()));
    let conversation = strands::Agent::builder()
        .model(clients.client(&agent.model, behaviour.calls_per_reply())?)
        .tools(tools)
        .tool_executor(ToolExecutorStrategy::Sequential)
        .conversation_manager(shortened_only_on_overflow()?)
        .printer(false)
        .build()?;
    RecordMessages::new(agent_run_id).register(&conversation);
    behaviour.register_hooks(&conversation);
    Ok((behaviour, conversation))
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
