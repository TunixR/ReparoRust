use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use strands::hooks::{AfterToolCallEvent, BeforeToolCallEvent, Hook};
use strands::types::ToolResultStatus;
use strands::{Agent, BoxError};

use super::around_tool_calls;

pub struct Limit {
    pub most: i32,
    pub counts_failures: bool,
}

#[derive(Clone)]
pub struct LimitToolCalls {
    limits: Arc<HashMap<String, Limit>>,
    counted: Arc<Mutex<HashMap<String, i32>>>,
}

impl LimitToolCalls {
    pub fn new(limits: impl IntoIterator<Item = (String, Limit)>) -> Self {
        Self {
            limits: Arc::new(limits.into_iter().collect()),
            counted: Arc::default(),
        }
    }

    pub fn register(self, agent: &Agent) {
        around_tool_calls(self, agent);
    }
}

#[strands::async_trait]
impl Hook<BeforeToolCallEvent> for LimitToolCalls {
    async fn handle(&self, event: &mut BeforeToolCallEvent) -> Result<(), BoxError> {
        let name = &event.tool_use().name;
        let Some(Limit { most, .. }) = self.limits.get(name) else {
            return Ok(());
        };
        let counted = self.counted.lock().unwrap_or_else(PoisonError::into_inner);
        if counted.get(name).is_some_and(|counted| counted >= most) {
            let reason = format!(
                "`{name}` has reached its limit of calls in this run: {most}. Go on without it"
            );
            event.set_cancel(reason);
        }
        Ok(())
    }
}

#[strands::async_trait]
impl Hook<AfterToolCallEvent> for LimitToolCalls {
    async fn handle(&self, event: &mut AfterToolCallEvent) -> Result<(), BoxError> {
        let name = &event.tool_use().name;
        let Some(limit) = self.limits.get(name) else {
            return Ok(());
        };
        let worked = event.result().status == ToolResultStatus::Success;
        let failed = event.error().is_some();
        if worked || (failed && limit.counts_failures) {
            let mut counted = self.counted.lock().unwrap_or_else(PoisonError::into_inner);
            *counted.entry(name.clone()).or_default() += 1;
        }
        Ok(())
    }
}
