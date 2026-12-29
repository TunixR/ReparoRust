use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use strands::hooks::{AfterInvocationEvent, AfterToolCallEvent, Hook};
use strands::types::ToolResultStatus;
use strands::{Agent, BoxError};

use crate::models::ToolGrant;

const MOST_REMINDERS: usize = 3;

struct Pending {
    tools: BTreeSet<String>,
    reminders: usize,
}

#[derive(Clone)]
pub struct RequireToolCalls(Arc<Mutex<Pending>>);

impl RequireToolCalls {
    pub fn new(grants: &[ToolGrant]) -> Self {
        let required = grants.iter().filter(|grant| grant.required);
        Self(Arc::new(Mutex::new(Pending {
            tools: required.map(|grant| grant.tool.name.clone()).collect(),
            reminders: 0,
        })))
    }

    pub fn register(self, agent: &Agent) {
        agent.add_hook_impl::<AfterToolCallEvent>(self.clone());
        agent.add_hook_impl::<AfterInvocationEvent<'_>>(self);
    }
}

#[strands::async_trait]
impl Hook<AfterToolCallEvent> for RequireToolCalls {
    async fn handle(&self, event: &mut AfterToolCallEvent) -> Result<(), BoxError> {
        if event.result().status == ToolResultStatus::Success {
            let mut pending = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            pending.tools.remove(&event.tool_use().name);
        }
        Ok(())
    }
}

#[strands::async_trait]
impl<'a> Hook<AfterInvocationEvent<'a>> for RequireToolCalls {
    async fn handle(&self, event: &mut AfterInvocationEvent<'a>) -> Result<(), BoxError> {
        let mut pending = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if pending.tools.is_empty() || pending.reminders == MOST_REMINDERS {
            return Ok(());
        }
        pending.reminders += 1;
        let missing: Vec<_> = pending
            .tools
            .iter()
            .map(|name| format!("`{name}`"))
            .collect();
        event.set_resume(format!(
            "You are not finished: {} has not worked yet. Call it before you finish. If a call is \
             refused, correct what its error says and call it again.",
            missing.join(", ")
        ));
        Ok(())
    }
}
