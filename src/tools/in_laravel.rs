use std::any::Any;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::Arc;

use futures_util::{FutureExt, StreamExt, stream};
use laravel::context::Context;
use serde_json::Value;
use strands::tools::{Tool, ToolContext, ToolStream};
use strands::types::ToolSpec;

use crate::recovery::panics;
use crate::recovery::robot::RobotHandle;

pub struct InLaravel {
    tool: Arc<dyn Tool>,
    robot: RobotHandle,
    context: Context,
}

impl InLaravel {
    pub fn new(tool: Arc<dyn Tool>, robot: RobotHandle) -> Self {
        Self {
            tool,
            robot,
            context: Context::current().expect("an agent runs in Laravel's context"),
        }
    }
}

impl Tool for InLaravel {
    fn name(&self) -> &str {
        self.tool.name()
    }

    fn description(&self) -> &str {
        self.tool.description()
    }

    fn tool_spec(&self) -> ToolSpec {
        let mut spec = self.tool.tool_spec();
        if let Some(schema) = &mut spec.input_schema {
            leave_out_optional_null(schema);
        }
        spec
    }

    fn stream(&self, context: ToolContext) -> ToolStream {
        let laravel = self.context.clone();
        let robot = self.robot.clone();
        let tool = Arc::clone(&self.tool);
        let running = stream::once(async move { tool.stream(context) })
            .flatten()
            .boxed();
        ToolStream::new(stream::unfold(running, move |mut running| {
            let robot = robot.clone();
            laravel.clone().scope(async move {
                let item = AssertUnwindSafe(running.next()).catch_unwind().await;
                let item = item.unwrap_or_else(|panic| stop_and_unwind(&robot, panic));
                Some((item?, running))
            })
        }))
    }
}

fn stop_and_unwind(robot: &RobotHandle, panic: Box<dyn Any + Send>) -> ! {
    robot.stop_the_recovery(panics::message_of(&*panic));
    resume_unwind(panic)
}

fn leave_out_optional_null(schema: &mut Value) {
    let required = schema.get("required").cloned().unwrap_or_default();
    let is_required = |name: &str| {
        let mut names = required.as_array().into_iter().flatten();
        names.any(|required| required == name)
    };
    let inputs = schema.get_mut("properties").and_then(Value::as_object_mut);
    for (name, rules) in inputs.into_iter().flatten() {
        if is_required(name) {
            continue;
        }
        let Some(types) = rules.get_mut("type").and_then(Value::as_array_mut) else {
            continue;
        };
        types.retain(|name| name != "null");
        if let [only] = types.as_slice() {
            rules["type"] = only.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use laravel::testing::prelude::*;
    use serde_json::json;
    use strands::InvokeOptions;
    use strands::testing::{MockModel, MockTurn};
    use strands::tools::FunctionTool;
    use strands::types::{ContentBlock, ToolUseBlock};

    use super::*;
    use crate::recovery::robot;

    #[laravel::test(app = crate::testing::create)]
    async fn a_tool_that_panics_stops_the_recovery(_app: Application) -> laravel::Result<()> {
        let tool = FunctionTool::builder("fall", "Falls over")
            .input_schema(json!({"type": "object", "properties": {}}))
            .callback(|_, _| async { panic!("the tool fell over") });
        let call = ContentBlock::ToolUse(ToolUseBlock::new("fall", "fall-1", json!({})));
        let model = MockModel::from_turns([
            MockTurn::content([call]),
            MockTurn::text("I go on without it."),
        ]);
        let (robot, _requests) = robot::handle();
        let mut agent = strands::Agent::builder()
            .model(model.clone())
            .tools([InLaravel::new(Arc::new(tool), robot.clone())])
            .printer(false)
            .build()?;
        let options = InvokeOptions::builder()
            .cancel_signal(robot.cancel_signal())
            .build();

        agent.invoke_with("Go.", options).await?;

        assert_eq!(model.call_count(), 1);
        assert_eq!(
            robot.still_wanted().unwrap_err().to_string(),
            "Reparo panicked: the tool fell over"
        );
        Ok(())
    }
}
