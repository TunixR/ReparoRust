use std::sync::Arc;

use laravel::Error;
use laravel::model::{create, update};
use serde_json::Value;

use super::bindings::Sources;
use super::deadlines::{DeadlinePassed, Deadlines};
use super::{agent_runner, conditions};
use crate::models::{Graph, GraphRun, Recovery, RunStatus, Step, StepRun, Transition};
use crate::recovery::live::LiveRecovery;

pub async fn run(
    graph: &Graph,
    graph_run: &mut GraphRun,
    recovery: &Recovery,
    live: &Arc<LiveRecovery>,
) -> laravel::Result<Result<Option<Value>, String>> {
    if let Some((agent, tool)) = graph.gone_tool() {
        let (agent, tool) = (&agent.name, &tool.name);
        return Err(Error::msg(format!(
            "The agent `{agent}` may call `{tool}`, a tool that Reparo no longer has"
        )));
    }
    let deadlines = Deadlines::start(graph);
    let most_steps = graph
        .max_steps
        .unwrap_or_else(|| i32::try_from(graph.steps.len()).unwrap_or(i32::MAX));
    let mut step = graph
        .steps
        .iter()
        .find(|step| step.is_first)
        .ok_or_else(|| Error::msg("The Recovery graph has no first step"))?;
    let mut condition: Option<&Value> = None;
    let mut sources = Sources::new(recovery)?;
    for position in 0..most_steps {
        live.robot.still_wanted()?;
        if let Some(agent) = graph.disabled_agent().await? {
            let (agent, step) = (&agent.name, &step.name);
            return Err(Error::msg(format!(
                "The agent `{agent}` was disabled, so the Recovery stopped before `{step}`"
            )));
        }
        update!(graph_run {
            last_step: Some(step.name.clone()),
        })
        .await?;
        let step_run = create!(StepRun {
            graph_run_id: graph_run.id,
            position,
            step_name: &step.name,
            condition: condition.cloned(),
            status: RunStatus::Running,
            started_at: laravel::now(),
        })
        .await?;
        let ran = run_step(step, step_run, &sources, live, &deadlines).await;
        let outputs = match ran {
            Err(error) if past_the_graphs_deadline(&error) => {
                return Ok(Err(error.to_string()));
            }
            ran => ran?,
        };
        let Some(transition) = next_transition(step, outputs.as_ref()) else {
            return Ok(Ok(outputs));
        };
        if let Some(outputs) = outputs {
            sources.add(step, outputs);
        }
        sources.set_variables(live.variables());
        condition = transition.condition.as_ref();
        step = graph
            .steps
            .iter()
            .find(|step| step.id == transition.target_step_id)
            .ok_or_else(|| Error::msg("A transition leaves the Recovery graph"))?;
    }
    Ok(Err(format!(
        "The Recovery reached its graph's limit of steps: {most_steps}"
    )))
}

fn past_the_graphs_deadline(error: &Error) -> bool {
    matches!(error.downcast_ref(), Some(DeadlinePassed::Recovery(_)))
}

async fn run_step(
    step: &Step,
    mut step_run: StepRun,
    sources: &Sources,
    live: &Arc<LiveRecovery>,
    deadlines: &Deadlines,
) -> laravel::Result<Option<Value>> {
    let ran = match sources.bind(step) {
        Ok(inputs) => agent_runner::run(&step.agent, inputs, live, step_run.id, deadlines).await,
        Err(error) => Err(error),
    };
    let status = match ran {
        Ok(_) => RunStatus::Completed,
        Err(_) => RunStatus::Failed,
    };
    let closed = update!(step_run {
        status,
        error: ran.as_ref().err().map(ToString::to_string),
        ended_at: Some(laravel::now()),
    })
    .await;
    ran.and_then(|outputs| closed.map(|()| outputs))
}

fn next_transition<'a>(step: &'a Step, outputs: Option<&Value>) -> Option<&'a Transition> {
    step.transitions
        .iter()
        .find(|transition| holds(transition, outputs))
}

fn holds(transition: &Transition, outputs: Option<&Value>) -> bool {
    let Some(condition) = &transition.condition else {
        return true;
    };
    let outputs = outputs.unwrap_or(&Value::Null);
    conditions::holds(condition, outputs).unwrap_or_else(|error| {
        tracing::warn!(
            transition = %transition.id,
            %error,
            "A transition's condition can't be evaluated, so it doesn't hold"
        );
        false
    })
}
