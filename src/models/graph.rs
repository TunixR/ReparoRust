use laravel::model::{HasMany, Relation, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use super::{Agent, Step, Tool, ToolGrant, Transition};

#[model]
pub struct Graph {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    #[default]
    pub enabled: bool,
    #[default]
    pub is_recovery_graph: bool,
    pub max_steps: Option<i32>,
    pub run_timeout_seconds: Option<f64>,
    pub step_timeout_seconds: Option<f64>,
    #[has_many]
    pub steps: HasMany<Step>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Graph {
    pub async fn enabled_recovery_graph() -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::is_recovery_graph.eq(true) & Self::enabled.eq(true))
            .with(
                Self::steps
                    .with(
                        Step::agent
                            .with(Agent::model)
                            .with(Agent::tool_grants.with(ToolGrant::tool)),
                    )
                    .with(Step::transitions.query(|query| query.order_by(Transition::priority))),
            )
            .first()
            .await
    }

    pub fn gone_tool(&self) -> Option<(&Agent, &Tool)> {
        let agents = self.steps.iter().map(|step| &*step.agent);
        agents
            .flat_map(|agent| {
                agent
                    .tool_grants
                    .iter()
                    .map(move |grant| (agent, &*grant.tool))
            })
            .find(|(_, tool)| tool.gone_at.is_some())
    }

    pub async fn disabled_agent(&self) -> laravel::Result<Option<Agent>> {
        let agents = self.steps.iter().map(|step| step.agent_id);
        Agent::query()
            .filter(Agent::id.is_in(agents) & Agent::enabled.eq(false))
            .first()
            .await
    }
}
