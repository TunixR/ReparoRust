use std::sync::Arc;

use laravel::Error;
use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::Value;
use strands::tools::{Tool, ToolExecutorStrategy};
use strands::types::ContentBlock;
use strands::{InvocationState, InvokeOptions};

use super::deadlines::Deadlines;
use crate::gui_agent::acting::Acting;
use crate::models::{Agent, AgentRun, AgentType};
use crate::providers::clients::{CallsPerReply, ModelClients};
use crate::recovery::live::LiveRecovery;
use crate::tools::hooks::{CheckToolInputs, LimitToolCalls, RequireToolCalls};
use crate::tools::in_laravel::InLaravel;
use crate::tools::registry;
use crate::traces::recorder::{RecordMessages, RecordToolCalls};

const REPORT_PROMPT: &str = "Given our conversation so far, please provide a report using \
                             structured output with the given tool.";
const COORDINATES: &str = "{{coordinates}}";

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
    let answered = match agent.r#type {
        AgentType::Reasons => deadlines.within(reason(agent, &agent_run, recovery)).await,
        AgentType::ActsOnUi => deadlines.within(act(agent, &agent_run, recovery)).await,
    };
    let closed = update!(agent_run {
        output: answered.as_ref().ok().cloned().flatten(),
        ended_at: Some(laravel::now()),
    })
    .await;
    answered.and_then(|output| closed.map(|()| output))
}

async fn reason(
    agent: &Agent,
    agent_run: &AgentRun,
    recovery: &Arc<LiveRecovery>,
) -> laravel::Result<Option<Value>> {
    let grants = &agent.tool_grants;
    let tools = grants
        .iter()
        .map(|grant| registry::tool(&grant.tool.name))
        .collect::<laravel::Result<_>>()?;
    let mut conversation =
        open_conversation(agent, agent_run, tools, CallsPerReply::Several).await?;
    RecordToolCalls::new(agent_run.id, grants).register(&conversation);
    CheckToolInputs::new(grants.iter().map(|grant| grant.tool.name.as_str()))
        .register(&conversation);
    LimitToolCalls::new(grants).register(&conversation);
    RequireToolCalls::new(grants).register(&conversation);
    let state = InvocationState::new();
    state.insert(Arc::clone(recovery));
    let working = InvokeOptions::builder()
        .invocation_state(state.clone())
        .build();
    let prompt = fill(&agent.prompt, &agent_run.inputs);
    let mut first = vec![ContentBlock::text(prompt)];
    if agent.needs_images {
        first.extend(recovery.robot.observe().await?.into_content());
    }
    conversation.invoke_with(first, working).await?;
    let Some(outputs) = &agent.outputs else {
        return Ok(None);
    };
    let reporting = InvokeOptions::builder()
        .invocation_state(state)
        .structured_output_schema_json(outputs.clone())
        .build();
    let report = conversation.invoke_with(REPORT_PROMPT, reporting).await?;
    Ok(report.structured_output_value().cloned())
}

async fn act(
    agent: &Agent,
    agent_run: &AgentRun,
    recovery: &LiveRecovery,
) -> laravel::Result<Option<Value>> {
    let space = agent.model.coordinate_space.ok_or_else(|| {
        let (agent, model) = (&agent.name, &agent.model.name);
        Error::msg(format!(
            "The agent `{agent}` acts on the UI, and its Model `{model}` has no coordinate space"
        ))
    })?;
    let (acting, observation) = Acting::start(agent_run.id, space, recovery).await?;
    let tools = acting.tools(&recovery.recovery_actions);
    let mut conversation = open_conversation(agent, agent_run, tools, CallsPerReply::One).await?;
    acting.clone().register(&conversation);
    let prompt = agent.prompt.replace(COORDINATES, &acting.coordinates());
    let prompt = fill(&prompt, &agent_run.inputs);
    let mut first = vec![ContentBlock::text(prompt)];
    first.extend(observation.into_content());
    conversation.invoke(first).await?;
    Ok(Some(acting.report()))
}

async fn open_conversation(
    agent: &Agent,
    agent_run: &AgentRun,
    tools: Vec<Arc<dyn Tool>>,
    calls: CallsPerReply,
) -> laravel::Result<strands::Agent> {
    let clients = laravel::resolve::<dyn ModelClients>().await?;
    let conversation = strands::Agent::builder()
        .model(clients.client(&agent.model, calls)?)
        .tools(tools.into_iter().map(InLaravel::new))
        .tool_executor(ToolExecutorStrategy::Sequential)
        .printer(false)
        .build()?;
    RecordMessages::new(agent_run.id).register(&conversation);
    Ok(conversation)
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
