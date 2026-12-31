use laravel::model::update;
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::auth::robot_keys::RobotEvenIfDisabled;
use crate::models::{Recovery, RunOutcome};

#[laravel::input]
pub struct RunOutcomeReport {
    #[serde(default)]
    success: bool,
}

pub async fn store(
    RobotEvenIfDisabled(robot_key): RobotEvenIfDisabled,
    Params(recovery_id): Params<String>,
    request: Request,
) -> laravel::Result<StatusCode> {
    let report: RunOutcomeReport = request.json()?;
    let recovery_id = Uuid::parse_str(&recovery_id).ok().or_abort(422)?;
    let mut recovery = Recovery::find_or_fail(recovery_id).await?;
    laravel::abort_if(recovery.robot_key_id != robot_key.id, 403)?;
    let run_outcome = if report.success {
        RunOutcome::Completed
    } else {
        RunOutcome::NotCompleted
    };
    update!(recovery { run_outcome }).await?;
    Ok(StatusCode::NO_CONTENT)
}
