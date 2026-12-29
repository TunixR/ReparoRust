use std::sync::Arc;

use strands::tool;
use strands::tools::ToolContext;

use super::process_models;
use crate::recovery::live::{Conclusion, LiveRecovery};

#[tool(
    description = "Say whether the Recovery repaired the run and, if it did, where the Robot \
        continues. This is the only way to name the Continuation, and it must succeed before you \
        finish. If a call is refused, its error says what is wrong and what is expected: correct \
        it and call again."
)]
pub async fn set_continuation(
    #[schemars(
        description = "False if the run was not repaired. The other inputs are then \
        ignored, and the Robot is told that the Recovery failed."
    )]
    recovered: bool,
    #[schemars(
        description = "True if the Recovery did the rest of the Process, so the Robot has \
        nothing left to run. The next two inputs are then ignored."
    )]
    process_finished: bool,
    #[schemars(
        description = "The Task id, in the Process model, of the Task the Robot runs next: \
        the id of its BPMN task, never the event_id of an Event. The Errored activity's Task means \
        'try it again', and an earlier one means 'go back'. Leave it out only if the run was not \
        repaired or the Process is finished."
    )]
    continue_from_task_id: Option<String>,
    #[schemars(
        description = "One 0-based pass for each loop around that Task, outermost first; \
        [] when the Task is in no loop."
    )]
    loop_iteration: Vec<i64>,
    #[tool(context)] context: &ToolContext,
) -> Result<String, String> {
    let recovery = context
        .invocation_state()
        .get::<Arc<LiveRecovery>>()
        .expect("an agent runs in a Recovery");
    if !recovered {
        recovery.conclude(Conclusion::NotRecovered);
        return Ok("The Robot is told that the run was not recovered.".into());
    }
    if process_finished {
        recovery.conclude(Conclusion::ProcessFinished);
        return Ok("The Process is finished: the Robot has nothing left to run.".into());
    }
    let task_id = continue_from_task_id.unwrap_or_default();
    let place = process_models::check(&recovery.process_model, &task_id, &loop_iteration)?;
    recovery.conclude(Conclusion::ContinueFrom {
        task_id,
        loop_iteration,
    });
    Ok(format!("The Robot continues from {place}."))
}
