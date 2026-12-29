use std::sync::Arc;

use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::Value;
use strands::tools::ToolExecutorStrategy;
use strands::{InvocationState, InvokeOptions};

use super::deadlines::Deadlines;
use crate::models::{Agent, AgentRun};
use crate::providers::clients::ModelClients;
use crate::recovery::live::LiveRecovery;
use crate::tools::hooks::{CheckToolInputs, LimitToolCalls, RequireToolCalls};
use crate::tools::in_laravel::InLaravel;
use crate::tools::registry;
use crate::traces::recorder::{RecordMessages, RecordToolCalls};

const REPORT_PROMPT: &str = "Given our conversation so far, please provide a report using \
                             structured output with the given tool.";

pub async fn run(
    agent: &Agent,
    inputs: Value,
    recovery: &Arc<LiveRecovery>,
    step_run_id: Uuid,
    deadlines: &Deadlines,
) -> laravel::Result<Option<Value>> {
    let prompt = fill(&agent.prompt, &inputs);
    let mut agent_run = create!(AgentRun {
        recovery_id: recovery.id,
        step_run_id,
        agent_id: agent.id,
        inputs,
        started_at: laravel::now(),
    })
    .await?;
    let answered = deadlines
        .within(converse(agent, prompt, agent_run.id, recovery))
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
    prompt: String,
    agent_run_id: Uuid,
    recovery: &Arc<LiveRecovery>,
) -> laravel::Result<Option<Value>> {
    let clients = laravel::resolve::<dyn ModelClients>().await?;
    let grants = &agent.tool_grants;
    let tools = grants
        .iter()
        .map(|grant| registry::tool(&grant.tool.name).map(InLaravel::new))
        .collect::<laravel::Result<Vec<_>>>()?;
    let mut conversation = strands::Agent::builder()
        .model(clients.client(&agent.model)?)
        .tools(tools)
        .tool_executor(ToolExecutorStrategy::Sequential)
        .printer(false)
        .build()?;
    RecordMessages::new(agent_run_id).register(&conversation);
    RecordToolCalls::new(agent_run_id, grants).register(&conversation);
    CheckToolInputs::new(grants).register(&conversation);
    LimitToolCalls::new(grants).register(&conversation);
    RequireToolCalls::new(grants).register(&conversation);
    let state = InvocationState::new();
    state.insert(Arc::clone(recovery));
    let working = InvokeOptions::builder()
        .invocation_state(state.clone())
        .build();
    conversation.invoke_with(prompt, working).await?;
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
