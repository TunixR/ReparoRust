mod check_tool_inputs;
pub mod inputs;
mod limit_tool_calls;
mod nullable;
mod offer_plain_inputs;
mod require_tool_calls;

pub use check_tool_inputs::CheckToolInputs;
pub use limit_tool_calls::{Limit, LimitToolCalls};
pub use offer_plain_inputs::offer_plain_inputs;
pub use require_tool_calls::RequireToolCalls;

use strands::Agent;
use strands::hooks::{AfterToolCallEvent, BeforeToolCallEvent, Hook};

pub fn around_tool_calls<H>(hook: H, agent: &Agent)
where
    H: Hook<BeforeToolCallEvent> + Hook<AfterToolCallEvent> + Clone,
{
    agent.add_hook_impl::<BeforeToolCallEvent>(hook.clone());
    agent.add_hook_impl::<AfterToolCallEvent>(hook);
}
