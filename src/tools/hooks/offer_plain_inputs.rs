use strands::Agent;
use strands::middleware::InvokeModelStage;

use super::inputs;

pub fn offer_plain_inputs(agent: &Agent) {
    agent.add_middleware(InvokeModelStage::input(|mut call| async move {
        let schemas = call.tool_specs.iter_mut();
        schemas
            .filter_map(|tool| tool.input_schema.as_mut())
            .for_each(inputs::offer_plainly);
        Ok(call)
    }));
}
