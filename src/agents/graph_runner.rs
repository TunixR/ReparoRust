use laravel::Error;
use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::Value;

use super::bindings::Sources;
use super::deadlines::{DeadlinePassed, Deadlines};
use super::{behaviours, conditions};
use crate::models::{Graph, GraphRun, Recovery, RunStatus, Step, StepRun, Transition};

const NO_CONTINUATION: &str = "No agent named a Task to continue from";

pub async fn run(graph: &Graph, recovery: &Recovery) -> laravel::Result<()> {
    let mut graph_run = create!(GraphRun {
        recovery_id: recovery.id,
        graph_id: Some(graph.id),
        status: RunStatus::Running,
        configuration: serde_json::to_value(graph)?,
        started_at: laravel::now(),
    })
    .await?;
    let ran = follow(graph, &mut graph_run, recovery).await;
    let (status, reason) = match &ran {
        Ok((status, reason)) => (*status, reason.clone()),
        Err(error) => (RunStatus::Failed, error.to_string()),
    };
    let closed = update!(graph_run {
        status,
        failure_reason: Some(reason),
        ended_at: Some(laravel::now()),
    })
    .await;
    ran.and(closed)
}

async fn follow(
    graph: &Graph,
    graph_run: &mut GraphRun,
    recovery: &Recovery,
) -> laravel::Result<(RunStatus, String)> {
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
    for position in 0.. {
        if position >= most_steps {
            let reason = format!("The Recovery reached its graph's limit of steps: {most_steps}");
            return Ok((RunStatus::Failed, reason));
        }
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
        let ran = run_step(step, step_run, &sources, recovery.id, &deadlines).await;
        let outputs = match ran {
            Err(error) if past_the_graphs_deadline(&error) => {
                return Ok((RunStatus::Failed, error.to_string()));
            }
            ran => ran?,
        };
        let Some(transition) = next_transition(step, outputs.as_ref()) else {
            break;
        };
        if let Some(outputs) = outputs {
            sources.add(step, outputs);
        }
        condition = transition.condition.as_ref();
        step = graph
            .steps
            .iter()
            .find(|step| step.id == transition.target_step_id)
            .ok_or_else(|| Error::msg("A transition leaves the Recovery graph"))?;
    }
    Ok((RunStatus::Completed, NO_CONTINUATION.to_owned()))
}

fn past_the_graphs_deadline(error: &Error) -> bool {
    matches!(error.downcast_ref(), Some(DeadlinePassed::Recovery(_)))
}

async fn run_step(
    step: &Step,
    mut step_run: StepRun,
    sources: &Sources,
    recovery_id: Uuid,
    deadlines: &Deadlines,
) -> laravel::Result<Option<Value>> {
    let ran = match sources.bind(step) {
        Ok(inputs) => {
            behaviours::run(&step.agent, inputs, recovery_id, step_run.id, deadlines).await
        }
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
