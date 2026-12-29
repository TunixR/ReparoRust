use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::Error;
use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::{Value, json};
use strands::hooks::{AfterToolsEvent, BeforeToolsEvent, Hook};
use strands::tools::{FunctionTool, Tool, ToolError};
use strands::types::{ContentBlock, ToolResultContent};
use strands::{Agent, BoxError};

use super::action_definitions::RecoveryActionDefinition;
use super::grounding::Grounding;
use super::observation::Observation;
use crate::models::{CoordinateSpace, PerformedAction};
use crate::recovery::live::LiveRecovery;
use crate::recovery::robot::{RequestError, RobotHandle};
use crate::tools::hooks::CheckToolInputs;

const FINISHED: &str = "finished";

#[derive(Clone)]
pub struct Acting(Arc<Run>);

struct Run {
    agent_run_id: Uuid,
    robot: RobotHandle,
    space: CoordinateSpace,
    progress: Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    seen: Seen,
    actions: Vec<Value>,
    finished: Option<Value>,
    broken: Option<Error>,
}

#[derive(Clone, Default)]
struct Seen {
    text: Option<String>,
    grounding: Option<Grounding>,
}

enum TurnError {
    ForTheModel(String),
    EndsTheRun(Error),
}

impl Acting {
    pub async fn start(
        agent_run_id: Uuid,
        space: CoordinateSpace,
        recovery: &LiveRecovery,
    ) -> laravel::Result<(Self, Observation)> {
        let acting = Self(Arc::new(Run {
            agent_run_id,
            robot: recovery.robot.clone(),
            space,
            progress: Mutex::default(),
        }));
        let observation = acting.observe().await?;
        Ok((acting, observation))
    }

    pub fn coordinates(&self) -> String {
        let grounding = self.progress().seen.grounding;
        grounding.map_or_else(String::new, |grounding| grounding.describe())
    }

    pub fn tools(&self, definitions: &[RecoveryActionDefinition]) -> Vec<Arc<dyn Tool>> {
        let actions = definitions.iter().map(|definition| self.action(definition));
        actions.chain([self.finished()]).collect()
    }

    pub fn register(self, agent: &Agent) {
        CheckToolInputs::new([FINISHED]).register(agent);
        agent.add_hook_impl::<BeforeToolsEvent<'_>>(self.clone());
        agent.add_hook_impl::<AfterToolsEvent<'_>>(self);
    }

    pub fn report(&self) -> Value {
        let mut progress = self.progress();
        let actions = std::mem::take(&mut progress.actions);
        let mut report = progress.finished.take().unwrap_or_else(
            || json!({"goal_reached": false, "summary": "Stopped without calling `finished`."}),
        );
        report["actions"] = actions.into();
        report
    }

    fn action(&self, definition: &RecoveryActionDefinition) -> Arc<dyn Tool> {
        let acting = self.clone();
        let schema = definition.schema_for_the_model();
        let tool =
            FunctionTool::builder(&definition.name, &definition.description).input_schema(schema);
        let definition = Arc::new(definition.clone());
        Arc::new(tool.callback(move |inputs, _| {
            let (acting, definition) = (acting.clone(), Arc::clone(&definition));
            async move {
                match acting.take_turn(&definition, inputs).await {
                    Ok(content) => Ok(serde_json::to_value(content)?),
                    Err(TurnError::ForTheModel(reason)) => Err(ToolError::msg(reason)),
                    Err(TurnError::EndsTheRun(error)) => {
                        let told = ToolError::msg(&error);
                        acting.progress().broken = Some(error);
                        Err(told)
                    }
                }
            }
        }))
    }

    fn finished(&self) -> Arc<dyn Tool> {
        let acting = self.clone();
        let schema = json!({
            "type": "object",
            "properties": {
                "goal_reached": {
                    "type": "boolean",
                    "description": "True if the task's goal was reached, false if it cannot be"
                },
                "summary": {"type": "string", "description": "What was done, and what the UI shows now"}
            },
            "required": ["goal_reached", "summary"],
            "additionalProperties": false
        });
        let tool = FunctionTool::builder(
            FINISHED,
            "End the work on the UI. Call it when the task's goal is reached, or when it clearly \
             cannot be reached.",
        );
        Arc::new(tool.input_schema(schema).callback(move |report, _| {
            acting.progress().finished = Some(report);
            async { Ok("The run is finished.".into()) }
        }))
    }

    async fn take_turn(
        &self,
        definition: &RecoveryActionDefinition,
        model_inputs: Value,
    ) -> Result<Vec<ToolResultContent>, TurnError> {
        let seen = self.progress().seen.clone();
        let robot_inputs = definition
            .read_call(model_inputs.clone(), seen.grounding)
            .map_err(TurnError::ForTheModel)?;
        let mut action = create!(PerformedAction {
            agent_run_id: self.0.agent_run_id,
            name: &definition.name,
            model_inputs,
            robot_inputs: robot_inputs.clone(),
            observation_text: seen.text,
            started_at: laravel::now(),
        })
        .await?;
        let answered = self.0.robot.perform(&definition.name, &robot_inputs).await;
        let worked = answered.as_ref().ok().map(|performed| performed.worked);
        let reported = json!({"name": definition.name, "worked": worked});
        self.progress().actions.push(reported);
        let performed = answered?;
        update!(action {
            worked,
            ended_at: Some(laravel::now()),
        })
        .await?;
        if !performed.worked {
            let reason = performed.error;
            return Err(TurnError::ForTheModel(
                reason.unwrap_or_else(|| "The Robot gave no reason".into()),
            ));
        }
        match self.observe().await {
            Ok(observation) => Ok(observation.into_content()),
            Err(RequestError::WrongAnswer(reason)) => Ok(vec![ToolResultContent::text(format!(
                "`{}` worked, but what the UI shows now is unknown: {reason}",
                definition.name
            ))]),
            Err(lost) => Err(lost.into()),
        }
    }

    async fn observe(&self) -> Result<Observation, RequestError> {
        self.progress().seen = Seen::default();
        let observation = self.0.robot.observe().await?;
        let size = observation.image.as_ref().map(|image| image.size);
        self.progress().seen = Seen {
            text: observation.text.clone(),
            grounding: size.map(|size| Grounding::new(self.0.space, size)),
        };
        Ok(observation)
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.0
            .progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl From<Error> for TurnError {
    fn from(error: Error) -> Self {
        Self::EndsTheRun(error)
    }
}

impl From<RequestError> for TurnError {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::WrongAnswer(_) => Self::ForTheModel(error.to_string()),
            RequestError::RobotLost => Self::EndsTheRun(error.into()),
        }
    }
}

#[strands::async_trait]
impl<'a> Hook<BeforeToolsEvent<'a>> for Acting {
    async fn handle(&self, event: &mut BeforeToolsEvent<'a>) -> Result<(), BoxError> {
        let blocks = event.message().content.iter();
        let calls = blocks.filter(|block| matches!(block, ContentBlock::ToolUse(_)));
        if calls.count() > 1 {
            event.set_cancel(
                "Nothing was performed: call one tool per turn, then look at what it did",
            );
        }
        Ok(())
    }
}

#[strands::async_trait]
impl<'a> Hook<AfterToolsEvent<'a>> for Acting {
    async fn handle(&self, event: &mut AfterToolsEvent<'a>) -> Result<(), BoxError> {
        let mut progress = self.progress();
        if let Some(error) = progress.broken.take() {
            return Err(error.into());
        }
        event.set_end_turn(progress.finished.is_some());
        Ok(())
    }
}
