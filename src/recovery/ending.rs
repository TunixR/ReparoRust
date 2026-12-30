use std::sync::Arc;

use laravel::db;
use laravel::model::{create, update};
use serde_json::Value;

use super::answer::Answer;
use super::hand_over::Refusal;
use super::live::{Conclusion, LiveRecovery};
use super::robot::RobotHandle;
use crate::agents::graph_runner;
use crate::models::{Graph, GraphRun, Recovery, RunStatus};

const NO_CONTINUATION: &str = "No agent named a Task to continue from";
const NOT_RECOVERED: &str = "An agent said that the run was not recovered";
const NO_SUCCESS: &str = "The last agent did not report success";

pub async fn reach(
    graph: &Graph,
    mut recovery: Recovery,
    robot: RobotHandle,
) -> laravel::Result<Answer> {
    let mut graph_run = create!(GraphRun {
        recovery_id: recovery.id,
        graph_id: Some(graph.id),
        status: RunStatus::Running,
        configuration: serde_json::to_value(graph)?,
        started_at: laravel::now(),
    })
    .await?;
    let live = Arc::new(LiveRecovery::new(&recovery, robot));
    let ran = graph_runner::run(graph, &mut graph_run, &recovery, &live).await;
    let done = |conclusion| Answer::done(&recovery, conclusion);
    let (status, failure_reason, answer) = match ran {
        Ok(Ok(outputs)) => match claimed(outputs.as_ref(), &live) {
            Ok(conclusion) => (RunStatus::Completed, None, done(conclusion)),
            Err(reason) => (
                RunStatus::Completed,
                Some(reason.to_owned()),
                done(Conclusion::NotRecovered),
            ),
        },
        Ok(Err(reason)) => (
            RunStatus::Failed,
            Some(reason),
            done(Conclusion::NotRecovered),
        ),
        Err(error) => (
            RunStatus::Failed,
            Some(error.to_string()),
            Refusal::internal(error).into(),
        ),
    };
    db::transaction(async |_| {
        update!(graph_run {
            status,
            failure_reason,
            answer: Some(answer.message.clone()),
            ended_at: Some(laravel::now()),
        })
        .await?;
        update!(recovery {
            claimed_success: Some(answer.claims_success),
        })
        .await
    })
    .await?;
    Ok(answer)
}

fn claimed(outputs: Option<&Value>, live: &LiveRecovery) -> Result<Conclusion, &'static str> {
    let conclusion = live.conclusion().ok_or(NO_CONTINUATION)?;
    if conclusion == Conclusion::NotRecovered {
        return Err(NOT_RECOVERED);
    }
    let success = outputs.and_then(|outputs| outputs.get("success"));
    if success == Some(&Value::Bool(true)) {
        Ok(conclusion)
    } else {
        Err(NO_SUCCESS)
    }
}
