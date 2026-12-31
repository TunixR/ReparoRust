use strands::hooks::{BeforeModelCallEvent, Hook};
use strands::{Agent, BoxError};

use super::images::{self, Replacement};

const DROPPED: &str = "An older image was here, and was dropped.";

pub struct KeepNewestImages {
    most: usize,
}

impl KeepNewestImages {
    pub fn new(most: usize) -> Self {
        Self { most }
    }

    pub fn register(self, agent: &Agent) {
        agent.add_hook_impl::<BeforeModelCallEvent<'_>>(self);
    }
}

#[strands::async_trait]
impl<'a> Hook<BeforeModelCallEvent<'a>> for KeepNewestImages {
    async fn handle(&self, event: &mut BeforeModelCallEvent<'a>) -> Result<(), BoxError> {
        let mut found = 0;
        for message in event.agent_mut().messages_mut().iter_mut().rev() {
            images::replace_in_message(&mut message.content, &mut |_| {
                found += 1;
                (found > self.most).then(|| Replacement::text(DROPPED))
            });
        }
        Ok(())
    }
}
