use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use strands::hooks::{AfterToolCallEvent, BeforeToolCallEvent, Hook};
use strands::types::ToolResultStatus;
use strands::{Agent, BoxError};

use super::around_tool_calls;
use crate::models::ToolGrant;

#[derive(Clone)]
pub struct LimitToolCalls {
    limits: Arc<HashMap<String, i32>>,
    worked: Arc<Mutex<HashMap<String, i32>>>,
}

impl LimitToolCalls {
    pub fn new(grants: &[ToolGrant]) -> Self {
        let limits = grants
            .iter()
            .map(|grant| (grant.tool.name.clone(), grant.max_calls));
        Self {
            limits: Arc::new(limits.collect()),
            worked: Arc::default(),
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
        let worked = self.worked.lock().unwrap_or_else(PoisonError::into_inner);
        let worked = worked.get(name).copied().unwrap_or_default();
        if let Some(limit) = self.limits.get(name).filter(|limit| worked >= **limit) {
            let reason = format!(
                "`{name}` has reached its limit of calls in this run: {limit}. Go on without it"
            );
            event.set_cancel(reason);
        }
        Ok(())
    }
}

#[strands::async_trait]
impl Hook<AfterToolCallEvent> for LimitToolCalls {
    async fn handle(&self, event: &mut AfterToolCallEvent) -> Result<(), BoxError> {
        if event.result().status == ToolResultStatus::Success {
            let mut worked = self.worked.lock().unwrap_or_else(PoisonError::into_inner);
            *worked.entry(event.tool_use().name.clone()).or_default() += 1;
        }
        Ok(())
    }
}
