use laravel::model::update;
use laravel::str::Uuid;

use super::writes;
use crate::models::{AgentRun, GraphRun, Recovery, RunStatus, StepRun};

const STOPPED: &str = "The backend stopped before the Recovery ended";

pub async fn fail_every_run_left_running() -> laravel::Result<()> {
    let left = GraphRun::query()
        .filter(GraphRun::status.eq(RunStatus::Running))
        .pluck(GraphRun::recovery_id)
        .await?;
    writes::transaction(async |_| {
        close_open_runs(&left, STOPPED).await?;
        update!(GraphRun::query().filter(GraphRun::recovery_id.is_in(&left)) {
            status: RunStatus::Failed,
            failure_reason: Some(STOPPED.to_owned()),
            ended_at: Some(laravel::now()),
        })
        .await?;
        update!(Recovery::query().filter(Recovery::id.is_in(&left)) {
            claimed_success: Some(false),
        })
        .await?;
        Ok(())
    })
    .await
}

pub async fn close_open_runs(recoveries: &[Uuid], reason: &str) -> laravel::Result<()> {
    let open_agent_runs = AgentRun::query()
        .filter(AgentRun::recovery_id.is_in(recoveries) & AgentRun::ended_at.is_null());
    update!(open_agent_runs {
        ended_at: Some(laravel::now())
    })
    .await?;
    let graph_runs = GraphRun::query()
        .filter(GraphRun::recovery_id.is_in(recoveries))
        .pluck(GraphRun::id)
        .await?;
    let open_step_runs = StepRun::query()
        .filter(StepRun::graph_run_id.is_in(graph_runs) & StepRun::status.eq(RunStatus::Running));
    update!(open_step_runs {
        status: RunStatus::Failed,
        error: Some(reason.to_owned()),
        ended_at: Some(laravel::now()),
    })
    .await?;
    Ok(())
}
