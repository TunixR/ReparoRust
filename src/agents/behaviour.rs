use std::sync::Arc;

use serde_json::Value;
use strands::InvocationState;
use strands::tools::Tool;

use crate::gui_agent::observation::Observation;
use crate::providers::clients::CallsPerReply;

pub struct Opening {
    pub prompt: String,
    pub observation: Option<Observation>,
}

#[strands::async_trait]
pub trait Behaviour: Send + Sync {
    fn calls_per_reply(&self) -> CallsPerReply;

    fn tools(&self) -> laravel::Result<Vec<Arc<dyn Tool>>>;

    fn register_hooks(&self, conversation: &strands::Agent);

    async fn opening(&self) -> laravel::Result<Opening>;

    async fn report(
        &self,
        conversation: &mut strands::Agent,
        state: InvocationState,
    ) -> laravel::Result<Option<Value>>;
}
