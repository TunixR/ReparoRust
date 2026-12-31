use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use laravel::str::Uuid;
use serde_json::Value;

use crate::models::{Agent, Graph, Tool};

pub type CalledAgents = BTreeMap<Uuid, Arc<Agent>>;

pub struct RecoveryGraph {
    pub graph: Graph,
    pub called_agents: Arc<CalledAgents>,
}

impl RecoveryGraph {
    pub async fn enabled() -> laravel::Result<Option<Self>> {
        let Some(graph) = Graph::enabled_recovery_graph().await? else {
            return Ok(None);
        };
        let called_agents = called_from(&graph).await?;
        Ok(Some(Self {
            graph,
            called_agents: Arc::new(called_agents),
        }))
    }

    pub fn configuration(&self) -> serde_json::Result<Value> {
        let mut configuration = serde_json::to_value(&self.graph)?;
        let called_agents: Vec<_> = self.called_agents.values().map(Arc::as_ref).collect();
        configuration["called_agents"] = serde_json::to_value(called_agents)?;
        Ok(configuration)
    }

    pub fn gone_tool(&self) -> Option<(&Agent, &Tool)> {
        let using = self.agents().filter(|agent| agent.uses_its_grants());
        let mut granted = using.flat_map(|agent| {
            let grants = agent.tool_grants.iter();
            grants.map(move |grant| (agent, &*grant.tool))
        });
        granted.find(|(_, tool)| tool.gone_at.is_some())
    }

    pub async fn disabled_agent(&self) -> laravel::Result<Option<Agent>> {
        let agents = self.agents().map(|agent| agent.id);
        Agent::query()
            .filter(Agent::id.is_in(agents) & Agent::enabled.eq(false))
            .first()
            .await
    }

    fn agents(&self) -> impl Iterator<Item = &Agent> {
        let of_the_steps = self.graph.steps.iter().map(|step| &*step.agent);
        of_the_steps.chain(self.called_agents.values().map(Arc::as_ref))
    }
}

async fn called_from(graph: &Graph) -> laravel::Result<CalledAgents> {
    let mut called_agents = CalledAgents::new();
    let steps = graph.steps.iter();
    let mut wanted: HashSet<_> = steps.flat_map(|step| called_by(&step.agent)).collect();
    while !wanted.is_empty() {
        let found = Agent::query()
            .filter(Agent::id.is_in(wanted))
            .scope(Agent::ready_to_run)
            .get()
            .await?;
        wanted = found.iter().flat_map(called_by).collect();
        called_agents.extend(found.into_iter().map(|agent| (agent.id, Arc::new(agent))));
        wanted.retain(|id| !called_agents.contains_key(id));
    }
    Ok(called_agents)
}

fn called_by(agent: &Agent) -> impl Iterator<Item = Uuid> {
    let grants = agent.agent_grants.iter();
    let used = grants.filter(|_| agent.uses_its_grants());
    used.map(|grant| grant.called_agent_id)
}
