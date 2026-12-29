use std::sync::Arc;

use futures_util::{StreamExt, stream};
use laravel::context::Context;
use serde_json::Value;
use strands::tools::{Tool, ToolContext, ToolStream};
use strands::types::ToolSpec;

pub struct InLaravel {
    tool: Arc<dyn Tool>,
    context: Context,
}

impl InLaravel {
    pub fn new(tool: Arc<dyn Tool>) -> Self {
        Self {
            tool,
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
            leave_out_null(schema);
        }
        spec
    }

    fn stream(&self, context: ToolContext) -> ToolStream {
        let laravel = self.context.clone();
        let running = self.tool.stream(context);
        ToolStream::new(stream::unfold(running, move |mut running| {
            laravel.clone().scope(async move {
                let item = running.next().await?;
                Some((item, running))
            })
        }))
    }
}

fn leave_out_null(schema: &mut Value) {
    let inputs = schema["properties"].as_object_mut();
    for rules in inputs.into_iter().flat_map(|inputs| inputs.values_mut()) {
        let Some(types) = rules["type"].as_array_mut() else {
            continue;
        };
        types.retain(|name| name != "null");
        if let [only] = types.as_slice() {
            rules["type"] = only.clone();
        }
    }
}
