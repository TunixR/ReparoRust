use std::sync::Arc;
use std::time::Duration;

use laravel::model::update;
use laravel::str::Uuid;
use laravel::task;
use serde_json::Value;

use super::answer::Answer;
use super::hand_over::{HandedOver, Refusal};
use super::live::{Conclusion, LiveRecovery};
use super::panics::caught;
use super::robot::{self, Interruption};
use super::socket::{RobotGone, RobotSocket};
use crate::agents::graph_runner;
use crate::models::{GraphRun, Recovery, RunStatus};
use crate::server::ServerShutdown;
use crate::traces::{unfinished, writes};

const LONGEST_WRITE: Duration = Duration::from_secs(5);
const NO_CONTINUATION: &str = "No agent named a Task to continue from";
const NOT_RECOVERED: &str = "An agent said that the run was not recovered";
const NO_SUCCESS: &str = "The last agent did not report success";

struct Ending {
    status: RunStatus,
    failure_reason: Option<String>,
    told: Result<Answer, RobotGone>,
}

pub async fn reach(
    HandedOver {
        graph,
        recovery,
        mut graph_run,
    }: HandedOver,
    socket: &mut RobotSocket,
    server: &ServerShutdown,
) -> laravel::Result<Result<Answer, RobotGone>> {
    let (robot, requests) = robot::handle();
    let live = Arc::new(LiveRecovery::new(&recovery, robot));
    let running = graph_runner::run(&graph, &mut graph_run, &recovery, &live);
    let ran = caught(robot::serve_while(socket, requests, server, running)).await;
    let ending = match ran {
        Ok(Ok(ran)) => ending_of(ran, &live),
        Ok(Err(interruption)) => Ending {
            status: RunStatus::Failed,
            failure_reason: Some(interruption.to_string()),
            told: match interruption {
                Interruption::RobotGone(gone) => Err(gone),
                Interruption::ServerShutdown => Ok(Refusal::ServerShutdown.into()),
            },
        },
        Err(panic) => ending_of(Err(panic), &live),
    };
    let Err(refused) = record(recovery.id, &ending).await else {
        return Ok(ending.told);
    };
    let failed = Ending {
        status: RunStatus::Failed,
        failure_reason: Some(refused.to_string()),
        told: match ending.told {
            Ok(_) => Ok(Refusal::internal(refused).into()),
            Err(gone) => {
                laravel::report(refused);
                Err(gone)
            }
        },
    };
    if let Err(error) = record(recovery.id, &failed).await {
        laravel::report(error);
    }
    Ok(failed.told)
}

async fn record(recovery_id: Uuid, ending: &Ending) -> laravel::Result<()> {
    let answer = ending.told.as_ref().ok();
    let written = writes::transaction(async |_| {
        if let (RunStatus::Failed, Some(reason)) = (ending.status, &ending.failure_reason) {
            unfinished::close_open_runs(&[recovery_id], reason).await?;
        }
        update!(GraphRun::query().filter(GraphRun::recovery_id.eq(recovery_id)) {
            status: ending.status,
            failure_reason: ending.failure_reason.clone(),
            answer: answer.map(|answer| answer.message.clone()),
            ended_at: Some(laravel::now()),
        })
        .await?;
        update!(Recovery::query().filter(Recovery::id.eq(recovery_id)) {
            claimed_success: Some(answer.is_some_and(|answer| answer.claims_success)),
            ended_by_robot: match &ending.told {
                Err(RobotGone::Aborted(reason)) => Some(reason.clone()),
                _ => None,
            },
        })
        .await?;
        Ok(())
    });
    task::timeout(LONGEST_WRITE, written).await.flatten()
}

fn ending_of(ran: laravel::Result<Result<Option<Value>, String>>, live: &LiveRecovery) -> Ending {
    let done = |conclusion| Answer::done(live, conclusion);
    let (status, failure_reason, answer) = match ran {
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
    };
    Ending {
        status,
        failure_reason,
        told: Ok(answer),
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
