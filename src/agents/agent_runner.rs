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
use tokio::select;

use super::behaviour::Behaviour;
use super::called_agents::{Caller, Calls};
use super::deadlines::Deadline;
use super::reasoning::Reasoning;
use super::recovery_graph::CalledAgents;
use crate::gui_agent::acting::Acting;
use crate::models::{Agent, AgentRun, AgentType};
use crate::providers::clients::ModelClients;
use crate::providers::prices;
use crate::recovery::live::LiveRecovery;
use crate::tools::hooks::offer_plain_inputs;
use crate::tools::in_laravel::InLaravel;
use crate::traces::recorder::RecordMessages;

#[derive(Clone)]
pub struct RunContext {
    pub recovery: Arc<LiveRecovery>,
    pub called_agents: Arc<CalledAgents>,
    pub deadline: Deadline,
}

pub enum Parent {
    Step(Uuid),
    Caller(Uuid),
}

pub async fn run(
    agent: &Agent,
    inputs: Value,
    parent: Parent,
    context: &RunContext,
) -> laravel::Result<AgentRun> {
    let (step_run_id, parent_run_id) = match parent {
        Parent::Step(id) => (Some(id), None),
        Parent::Caller(id) => (None, Some(id)),
    };
    let mut agent_run = create!(AgentRun {
        recovery_id: context.recovery.id,
        step_run_id,
        parent_run_id,
        agent_id: agent.id,
        inputs,
        started_at: laravel::now(),
    })
    .await?;
    let ((answered, usage), prices) = task::join!(
        answer(agent, &agent_run, context),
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
    answered.and_then(|_| closed.map(|()| agent_run))
}

fn as_bigint(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

async fn answer(
    agent: &Agent,
    agent_run: &AgentRun,
    context: &RunContext,
) -> (laravel::Result<Option<Value>>, Usage) {
    let RunContext {
        recovery, deadline, ..
    } = context;
    let (calls, mut faults) = Calls::one_at_a_time();
    let caller = Caller {
        run_id: agent_run.id,
        context: context.clone(),
        calls,
    };
    let (behaviour, mut conversation) = match open_conversation(agent, &caller).await {
        Ok(opened) => opened,
        Err(error) => return (Err(error), Usage::default()),
    };
    let conversing = converse(&mut conversation, behaviour.as_ref(), agent_run, recovery);
    let conversing = async {
        select! {
            biased;
            Some(fault) = faults.recv() => Err(fault),
            answered = conversing => answered,
        }
    };
    let answered = recovery
        .robot
        .until_cancelled(deadline.within(conversing))
        .await;
    caller.calls.end().await;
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
    caller: &'a Caller,
) -> laravel::Result<Box<dyn Behaviour + 'a>> {
    let recovery = &caller.context.recovery;
    Ok(match agent.r#type {
        AgentType::Reasons => Box::new(Reasoning::new(agent, caller)),
        AgentType::ActsOnUi => Box::new(Acting::new(agent, caller.run_id, Arc::clone(recovery))?),
    })
}

async fn open_conversation<'a>(
    agent: &'a Agent,
    caller: &'a Caller,
) -> laravel::Result<(Box<dyn Behaviour + 'a>, strands::Agent)> {
    let behaviour = behaviour_of(agent, caller)?;
    let clients = laravel::resolve::<dyn ModelClients>().await?;
    let conversation = strands::Agent::builder()
        .model(clients.client(&agent.model, behaviour.calls_per_reply())?)
        .tools(behaviour.tools()?.into_iter().map(InLaravel::new))
        .tool_executor(ToolExecutorStrategy::Sequential)
        .conversation_manager(shortened_only_on_overflow()?)
        .printer(false)
        .build()?;
    RecordMessages::new(caller.run_id).register(&conversation);
    offer_plain_inputs(&conversation);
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
