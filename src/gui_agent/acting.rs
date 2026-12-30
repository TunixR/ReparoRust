use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::Error;
use laravel::model::{create, update};
use laravel::str::Uuid;
use serde_json::{Value, json};
use strands::hooks::{AfterToolsEvent, BeforeToolsEvent, Hook};
use strands::tools::{FunctionTool, Tool, ToolError};
use strands::types::{ContentBlock, ToolResultContent};
use strands::{BoxError, InvocationState};

use super::action_definitions::RecoveryActionDefinition;
use super::grounding::Grounding;
use super::observation::Observation;
use crate::agents::behaviour::{Behaviour, Opening};
use crate::models::{Agent, CoordinateSpace, PerformedAction};
use crate::providers::clients::CallsPerReply;
use crate::recovery::live::LiveRecovery;
use crate::recovery::robot::RequestError;
use crate::tools::hooks::CheckToolInputs;

const FINISHED: &str = "finished";
const COORDINATES: &str = "{{coordinates}}";

#[derive(Clone)]
pub struct Acting(Arc<Run>);

struct Run {
    agent_run_id: Uuid,
    prompt: String,
    space: CoordinateSpace,
    recovery: Arc<LiveRecovery>,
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
    pub fn new(
        agent: &Agent,
        agent_run_id: Uuid,
        recovery: Arc<LiveRecovery>,
    ) -> laravel::Result<Self> {
        let space = agent.model.coordinate_space.ok_or_else(|| {
            let (agent, model) = (&agent.name, &agent.model.name);
            Error::msg(format!(
                "The agent `{agent}` acts on the UI, and its Model `{model}` has no coordinate space"
            ))
        })?;
        Ok(Self(Arc::new(Run {
            agent_run_id,
            prompt: agent.prompt.clone(),
            space,
            recovery,
            progress: Mutex::default(),
        })))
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
        let answered = self
            .0
            .recovery
            .robot
            .perform(&definition.name, &robot_inputs)
            .await;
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
        let observation = self.0.recovery.robot.observe().await?;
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

#[strands::async_trait]
impl Behaviour for Acting {
    fn calls_per_reply(&self) -> CallsPerReply {
        CallsPerReply::One
    }

    fn tools(&self) -> laravel::Result<Vec<Arc<dyn Tool>>> {
        let definitions = self.0.recovery.recovery_actions.iter();
        let actions = definitions.map(|definition| self.action(definition));
        Ok(actions.chain([self.finished()]).collect())
    }

    fn register_hooks(&self, conversation: &strands::Agent) {
        CheckToolInputs::new([FINISHED]).register(conversation);
        conversation.add_hook_impl::<BeforeToolsEvent<'_>>(self.clone());
        conversation.add_hook_impl::<AfterToolsEvent<'_>>(self.clone());
    }

    async fn opening(&self) -> laravel::Result<Opening> {
        let observation = self.observe().await?;
        let grounding = self.progress().seen.grounding;
        let coordinates = grounding.map_or_else(String::new, |grounding| grounding.describe());
        Ok(Opening {
            prompt: self.0.prompt.replace(COORDINATES, &coordinates),
            observation: Some(observation),
        })
    }

    async fn report(
        &self,
        _: &mut strands::Agent,
        _: InvocationState,
    ) -> laravel::Result<Option<Value>> {
        let mut progress = self.progress();
        let actions = std::mem::take(&mut progress.actions);
        let mut report = progress.finished.take().unwrap_or_else(
            || json!({"goal_reached": false, "summary": "Stopped without calling `finished`."}),
        );
        report["actions"] = actions.into();
        Ok(Some(report))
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
