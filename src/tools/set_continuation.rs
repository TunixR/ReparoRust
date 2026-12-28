use serde::Deserialize;
use serde_json::{Value, json};

use super::process_models;
use super::registry::RegisteredTool;
use crate::models::ToolRole;
use crate::recovery::live::{Conclusion, LiveRecovery};

pub const TOOL: RegisteredTool = RegisteredTool {
    name: "set_continuation",
    description: "Say whether the Recovery repaired the run and, if it did, where the Robot \
        continues. This is the only way to name the Continuation, and it must succeed before you \
        finish. If a call is refused, its error says what is wrong and what is expected: correct \
        it and call again.",
    role: ToolRole::NamesTheContinuation,
    input_schema,
    run,
};

#[derive(Deserialize)]
struct Inputs {
    recovered: bool,
    process_finished: bool,
    continue_from_task_id: Option<String>,
    loop_iteration: Vec<i64>,
}

fn input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "recovered": {
                "type": "boolean",
                "description": "False if the run was not repaired. The other inputs are then \
                    ignored, and the Robot is told that the Recovery failed."
            },
            "process_finished": {
                "type": "boolean",
                "description": "True if the Recovery did the rest of the Process, so the Robot has \
                    nothing left to run. The next two inputs are then ignored."
            },
            "continue_from_task_id": {
                "type": "string",
                "description": "The Task id, in the Process model, of the Task the Robot runs \
                    next: the id of its BPMN task, never the event_id of an Event. The \
                    Errored activity's Task means 'try it again', and an earlier one means 'go \
                    back'. Leave it out only if the run was not repaired or the Process is \
                    finished."
            },
            "loop_iteration": {
                "type": "array",
                "items": {"type": "integer"},
                "description": "One 0-based pass for each loop around that Task, outermost first; \
                    [] when the Task is in no loop."
            }
        },
        "required": ["recovered", "process_finished", "loop_iteration"],
        "additionalProperties": false
    })
}

fn run(inputs: Value, recovery: &LiveRecovery) -> Result<String, String> {
    let inputs: Inputs = serde_json::from_value(inputs).map_err(|error| error.to_string())?;
    if !inputs.recovered {
        recovery.conclude(Conclusion::NotRecovered);
        return Ok("The Robot is told that the run was not recovered.".into());
    }
    if inputs.process_finished {
        recovery.conclude(Conclusion::ProcessFinished);
        return Ok("The Process is finished: the Robot has nothing left to run.".into());
    }
    let task_id = inputs.continue_from_task_id.unwrap_or_default();
    let passes = inputs.loop_iteration;
    let place = process_models::check(&recovery.process_model, &task_id, &passes)?;
    recovery.conclude(Conclusion::ContinueFrom {
        task_id,
        loop_iteration: passes,
    });
    Ok(format!("The Robot continues from {place}."))
}
