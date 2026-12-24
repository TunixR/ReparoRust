use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::{Map, Value};
use strands::InvokeOptions;

use crate::models::{Agent, AgentRun, Recovery};
use crate::providers::clients::ModelClients;
use crate::traces::recorder;

const REPORT_PROMPT: &str = "Given our conversation so far, please provide a report using \
                             structured output with the given tool.";

pub async fn run(agent: &Agent, recovery: &Recovery, step_run_id: Uuid) -> laravel::Result<()> {
    let inputs = declared(&agent.inputs, &recovery.inputs());
    let prompt = fill(&agent.prompt, &inputs);
    let mut agent_run = create!(AgentRun {
        recovery_id: recovery.id,
        step_run_id,
        agent_id: agent.id,
        inputs: Value::Object(inputs),
        started_at: laravel::now(),
    })
    .await?;
    let answered = converse(agent, prompt, agent_run.id).await;
    let closed = update!(agent_run {
        output: answered.as_ref().ok().cloned().flatten(),
        ended_at: Some(laravel::now()),
    })
    .await;
    answered.and(closed)
}

async fn converse(
    agent: &Agent,
    prompt: String,
    agent_run_id: Uuid,
) -> laravel::Result<Option<Value>> {
    let clients = laravel::resolve::<dyn ModelClients>().await?;
    let mut conversation = strands::Agent::builder()
        .model(clients.client(&agent.model)?)
        .printer(false)
        .build()?;
    recorder::record_messages(&conversation, agent_run_id);
    conversation.invoke(prompt).await?;
    let Some(outputs) = &agent.outputs else {
        return Ok(None);
    };
    let reporting = InvokeOptions::builder()
        .structured_output_schema_json(outputs.clone())
        .build();
    let report = conversation.invoke_with(REPORT_PROMPT, reporting).await?;
    Ok(report.structured_output_value().cloned())
}

fn declared(schema: &Value, available: &Value) -> Map<String, Value> {
    schema["properties"]
        .as_object()
        .into_iter()
        .flat_map(Map::keys)
        .map(|name| (name.clone(), available[name].clone()))
        .collect()
}

fn fill(prompt: &str, inputs: &Map<String, Value>) -> String {
    let mut unplaced: Vec<_> = inputs.iter().collect();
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
