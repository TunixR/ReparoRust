use std::sync::Arc;

use laravel::db;
use laravel::model::{create, update};
use serde_json::Value;

use super::answer::Answer;
use super::hand_over::Refusal;
use super::live::{Conclusion, LiveRecovery};
use super::robot;
use super::socket::{RobotGone, RobotSocket};
use crate::agents::graph_runner;
use crate::agents::recovery_graph::RecoveryGraph;
use crate::models::{GraphRun, Recovery, RunStatus};

const NO_CONTINUATION: &str = "No agent named a Task to continue from";
const NOT_RECOVERED: &str = "An agent said that the run was not recovered";
const NO_SUCCESS: &str = "The last agent did not report success";

pub async fn reach(
    recovery_graph: &RecoveryGraph,
    mut recovery: Recovery,
    socket: &mut RobotSocket,
) -> laravel::Result<Result<Answer, RobotGone>> {
    let mut graph_run = create!(GraphRun {
        recovery_id: recovery.id,
        graph_id: Some(recovery_graph.graph.id),
        status: RunStatus::Running,
        configuration: recovery_graph.configuration()?,
        started_at: laravel::now(),
    })
    .await?;
    let (robot, requests) = robot::handle();
    let live = Arc::new(LiveRecovery::new(&recovery, robot));
    let running = graph_runner::run(recovery_graph, &mut graph_run, &recovery, &live);
    let ran = robot::serve_while(socket, requests, running).await;
    let (status, failure_reason, ending) = match ran {
        Ok(ran) => {
            let (status, failure_reason, answer) = answer_to(ran, &live);
            (status, failure_reason, Ok(answer))
        }
        Err(gone) => (RunStatus::Failed, Some(gone.to_string()), Err(gone)),
    };
    let answer = ending.as_ref().ok();
    db::transaction(async |_| {
        update!(graph_run {
            status,
            failure_reason,
            answer: answer.map(|answer| answer.message.clone()),
            ended_at: Some(laravel::now()),
        })
        .await?;
        update!(recovery {
            claimed_success: Some(answer.is_some_and(|answer| answer.claims_success)),
            ended_by_robot: match &ending {
                Err(RobotGone::Aborted(reason)) => Some(reason.clone()),
                _ => None,
            },
        })
        .await
    })
    .await?;
    Ok(ending)
}

fn answer_to(
    ran: laravel::Result<Result<Option<Value>, String>>,
    live: &LiveRecovery,
) -> (RunStatus, Option<String>, Answer) {
    let done = |conclusion| Answer::done(live, conclusion);
    match ran {
        Ok(Ok(outputs)) => match claimed(outputs.as_ref(), live) {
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
    }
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
