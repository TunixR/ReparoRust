use laravel::model::{create, update};
use laravel::str::Uuid;

use super::behaviours;
use crate::models::{Graph, GraphRun, Recovery, RunStatus, Step, StepRun};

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
    let ran = run_steps(graph, graph_run.id, recovery).await;
    let (status, reason) = match &ran {
        Ok(()) => (RunStatus::Completed, NO_CONTINUATION.to_owned()),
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

async fn run_steps(graph: &Graph, graph_run_id: Uuid, recovery: &Recovery) -> laravel::Result<()> {
    let first = graph
        .steps
        .iter()
        .find(|step| step.is_first)
        .ok_or_else(|| laravel::Error::msg("The Recovery graph has no first step"))?;
    run_step(first, graph_run_id, recovery).await
}

async fn run_step(step: &Step, graph_run_id: Uuid, recovery: &Recovery) -> laravel::Result<()> {
    let mut step_run = create!(StepRun {
        graph_run_id,
        position: 0,
        step_name: &step.name,
        status: RunStatus::Running,
        started_at: laravel::now(),
    })
    .await?;
    let ran = behaviours::run(&step.agent, recovery, step_run.id).await;
    let status = match ran {
        Ok(()) => RunStatus::Completed,
        Err(_) => RunStatus::Failed,
    };
    let closed = update!(step_run {
        status,
        error: ran.as_ref().err().map(ToString::to_string),
        ended_at: Some(laravel::now()),
    })
    .await;
    ran.and(closed)
}
