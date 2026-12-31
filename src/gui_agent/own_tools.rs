use serde_json::{Value, json};
use strands::tools::{FunctionTool, FunctionToolBuilder};

pub const FINISHED: &str = "finished";
pub const ALTER_VARIABLE: &str = "alter_variable";
pub const WAIT: &str = "wait";
pub const NAMES: [&str; 3] = [FINISHED, ALTER_VARIABLE, WAIT];

const LONGEST_WAIT_SECONDS: u32 = 30;

pub fn finished(outputs: Option<&Value>) -> FunctionToolBuilder {
    let mut schema = json!({
        "type": "object",
        "properties": {
            "goal_reached": {
                "type": "boolean",
                "description": "True if the task's goal was reached, false if it cannot be"
            },
            "summary": {"type": "string", "description": "What was done, and what the UI shows now"}
        },
        "required": ["goal_reached", "summary"],
        "additionalProperties": false
    });
    let arguments = schema["properties"].as_object_mut().expect("arguments");
    for (name, rules) in declared(outputs) {
        arguments.entry(name).or_insert_with(|| rules.clone());
    }
    let required = outputs.and_then(|outputs| outputs["required"].as_array());
    for name in required.into_iter().flatten() {
        let names = schema["required"].as_array_mut().expect("a list of names");
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    FunctionTool::builder(
        FINISHED,
        "End the work on the UI. Call it when the task's goal is reached, or when it clearly \
         cannot be reached.",
    )
    .input_schema(schema)
}

pub fn alter_variable() -> FunctionToolBuilder {
    FunctionTool::builder(
        ALTER_VARIABLE,
        "Change the value of one of the Process's Variables. The run continues with the new value.",
    )
    .input_schema(json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "description": "The Variable to change"},
            "value": {"description": "Its new value, of the same JSON type as the one it has"}
        },
        "required": ["name", "value"],
        "additionalProperties": false
    }))
}

pub fn wait() -> FunctionToolBuilder {
    FunctionTool::builder(
        WAIT,
        format!(
            "Wait while the UI is still changing, {LONGEST_WAIT_SECONDS} seconds at most, and see \
             it again."
        ),
    )
    .input_schema(json!({
        "type": "object",
        "properties": {
            "seconds": {
                "type": "number",
                "description": "How long to wait",
                "minimum": 0,
                "maximum": LONGEST_WAIT_SECONDS
            }
        },
        "required": ["seconds"],
        "additionalProperties": false
    }))
}

pub fn declared(outputs: Option<&Value>) -> impl Iterator<Item = (&String, &Value)> {
    outputs
        .and_then(|outputs| outputs["properties"].as_object())
        .into_iter()
        .flatten()
}
