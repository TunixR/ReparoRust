use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use laravel::context::Context;
use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::Value;
use strands::tools::{Tool, ToolContext, ToolStream};
use strands::types::{ToolResultBlock, ToolResultContent, ToolSpec};

use super::inputs;
use super::registry::{self, RegisteredTool};
use crate::models::{Agent, ToolCall, ToolGrant};
use crate::recovery::live::LiveRecovery;

#[derive(Clone)]
pub struct GrantedTool(Arc<Granted>);

struct Granted {
    tool: &'static RegisteredTool,
    max_calls: i32,
    required: bool,
    calls_that_worked: AtomicI32,
    failure: Mutex<Option<laravel::Error>>,
    agent_run_id: Uuid,
    recovery: Arc<LiveRecovery>,
    context: Context,
}

impl GrantedTool {
    pub fn new(
        agent: &Agent,
        grant: &ToolGrant,
        agent_run_id: Uuid,
        recovery: &Arc<LiveRecovery>,
    ) -> laravel::Result<Self> {
        Ok(Self(Arc::new(Granted {
            tool: registry::granted(agent, grant)?,
            max_calls: grant.max_calls,
            required: grant.required,
            calls_that_worked: AtomicI32::new(0),
            failure: Mutex::new(None),
            agent_run_id,
            recovery: Arc::clone(recovery),
            context: Context::current().expect("an agent runs in Laravel's context"),
        })))
    }

    pub fn take_failure(&self) -> Option<laravel::Error> {
        self.0
            .failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    pub fn is_required_and_has_not_worked(&self) -> bool {
        self.0.required && self.0.calls_that_worked.load(Ordering::Relaxed) == 0
    }
}

impl Tool for GrantedTool {
    fn name(&self) -> &str {
        self.0.tool.name
    }

    fn description(&self) -> &str {
        self.0.tool.description
    }

    fn tool_spec(&self) -> ToolSpec {
        let tool = self.0.tool;
        ToolSpec::new(tool.name, tool.description).with_input_schema((tool.input_schema)())
    }

    fn stream(&self, context: ToolContext) -> ToolStream {
        let granted = Arc::clone(&self.0);
        let call = context.tool_use().clone();
        ToolStream::from_future(self.0.context.clone().scope(async move {
            let answered = granted.call(call.input).await.unwrap_or_else(|error| {
                *granted
                    .failure
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(error);
                Err("Reparo failed to run the tool".to_owned())
            });
            let id = call.tool_use_id;
            match answered {
                Ok(text) => ToolResultBlock::success(id, vec![ToolResultContent::text(text)]),
                Err(text) => ToolResultBlock::error(id, vec![ToolResultContent::text(text)]),
            }
            .into()
        }))
    }
}

impl Granted {
    async fn call(&self, inputs: Value) -> laravel::Result<Result<String, String>> {
        let mut call = create!(ToolCall {
            agent_run_id: self.agent_run_id,
            name: self.tool.name,
            inputs: inputs.clone(),
            started_at: laravel::now(),
        })
        .await?;
        let answered = self.run(inputs);
        let (Ok(text) | Err(text)) = &answered;
        update!(call {
            output: Some(text.clone()),
            succeeded: Some(answered.is_ok()),
            ended_at: Some(laravel::now()),
        })
        .await?;
        Ok(answered)
    }

    fn run(&self, inputs: Value) -> Result<String, String> {
        if self.calls_that_worked.load(Ordering::Relaxed) >= self.max_calls {
            return Err(format!(
                "`{}` has reached its limit of calls in this run: {}. Go on without it",
                self.tool.name, self.max_calls
            ));
        }
        let inputs = inputs::check(&(self.tool.input_schema)(), inputs)?;
        let text = (self.tool.run)(inputs, &self.recovery)?;
        self.calls_that_worked.fetch_add(1, Ordering::Relaxed);
        Ok(text)
    }
}
