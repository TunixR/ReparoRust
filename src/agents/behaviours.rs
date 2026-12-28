use std::sync::Arc;

use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::Value;
use strands::InvokeOptions;
use strands::hooks::AfterToolCallEvent;
use strands::tools::{Tool, ToolExecutorStrategy};

use super::deadlines::Deadlines;
use crate::models::{Agent, AgentRun};
use crate::providers::clients::ModelClients;
use crate::recovery::live::LiveRecovery;
use crate::tools::granted::GrantedTool;
use crate::traces::recorder;

const MOST_REMINDERS: usize = 3;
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
    let tools = agent
        .tool_grants
        .iter()
        .map(|grant| GrantedTool::new(agent, grant, agent_run_id, recovery))
        .collect::<laravel::Result<Vec<_>>>()?;
    let mut conversation = strands::Agent::builder()
        .model(clients.client(&agent.model)?)
        .tools(tools.iter().cloned())
        .tool_executor(ToolExecutorStrategy::Sequential)
        .printer(false)
        .build()?;
    recorder::record_messages(&conversation, agent_run_id);
    let called = tools.clone();
    conversation.add_hook(move |_: &mut AfterToolCallEvent| {
        let failure = called.iter().find_map(GrantedTool::take_failure);
        failure.map_or(Ok(()), |error| Err(strands::Error::other(error)))
    });
    conversation.invoke(prompt).await?;
    for _ in 0..MOST_REMINDERS {
        let missing: Vec<_> = tools
            .iter()
            .filter(|tool| tool.is_required_and_has_not_worked())
            .map(|tool| format!("`{}`", tool.name()))
            .collect();
        if missing.is_empty() {
            break;
        }
        conversation.invoke(reminder(&missing.join(", "))).await?;
    }
    let Some(outputs) = &agent.outputs else {
        return Ok(None);
    };
    let reporting = InvokeOptions::builder()
        .structured_output_schema_json(outputs.clone())
        .build();
    let report = conversation.invoke_with(REPORT_PROMPT, reporting).await?;
    Ok(report.structured_output_value().cloned())
}

fn reminder(missing: &str) -> String {
    format!(
        "You are not finished: {missing} has not worked yet. Call it before you finish. If a call \
         is refused, correct what its error says and call it again."
    )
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
