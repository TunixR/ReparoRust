use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laravel::Error;
use laravel::model::{create, update};
use laravel::str::Uuid;
use laravel::task;
use serde_json::{Value, json};
use strands::hooks::{AfterInvocationEvent, AfterToolsEvent, BeforeToolsEvent, Hook};
use strands::tools::{FunctionTool, FunctionToolBuilder, Tool, ToolError};
use strands::types::{ContentBlock, ToolResultContent};
use strands::{BoxError, InvocationState};
use tokio::select;

use super::action_definitions::RecoveryActionDefinition;
use super::grounding::Grounding;
use super::limits::Limits;
use super::newest_images::KeepNewestImages;
use super::observation::Observation;
use super::own_tools;
use crate::agents::behaviour::{Behaviour, Opening};
use crate::models::{Agent, CoordinateSpace, PerformedAction};
use crate::providers::clients::CallsPerReply;
use crate::recovery::live::LiveRecovery;
use crate::recovery::robot::RequestError;
use crate::tools::hooks::CheckToolInputs;
use crate::traces::recorder::RecordToolCalls;
use crate::traces::screenshots::Screenshot;

const COORDINATES: &str = "{{coordinates}}";

#[derive(Clone)]
pub struct Acting(Arc<Run>);

struct Run {
    agent_run_id: Uuid,
    prompt: String,
    outputs: Option<Value>,
    space: CoordinateSpace,
    max_images: usize,
    observation_tags: bool,
    recovery: Arc<LiveRecovery>,
    progress: Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    seen: Seen,
    actions: Vec<Value>,
    limits: Limits,
    reply_was_usable: bool,
    finished: Option<Value>,
    broken: Option<Error>,
}

#[derive(Clone, Default)]
struct Seen {
    text: Option<String>,
    grounding: Option<Grounding>,
    screenshot: Option<Screenshot>,
}

enum TurnError {
    Unusable(String),
    NotPerformed(String),
    EndsTheRun(Error),
}

impl Progress {
    fn is_over(&self) -> bool {
        self.finished.is_some() || self.limits.reached().is_some()
    }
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
            outputs: agent.outputs.clone(),
            space,
            max_images: usize::try_from(agent.model.max_images)?,
            observation_tags: agent.model.observation_tags,
            recovery,
            progress: Mutex::default(),
        })))
    }

    fn tool<F>(
        &self,
        tool: FunctionToolBuilder,
        turn: impl Fn(Self, Value) -> F + Send + Sync + 'static,
    ) -> Arc<dyn Tool>
    where
        F: Future<Output = Result<Vec<ToolResultContent>, TurnError>> + Send + 'static,
    {
        let acting = self.clone();
        Arc::new(tool.callback(move |inputs, _| {
            let acting = acting.clone();
            let turn = turn(acting.clone(), inputs);
            async move {
                let taken = turn.await;
                let usable = !matches!(taken, Err(TurnError::Unusable(_)));
                acting.progress().reply_was_usable = usable;
                match taken {
                    Ok(content) => Ok(serde_json::to_value(content)?),
                    Err(TurnError::Unusable(reason) | TurnError::NotPerformed(reason)) => {
                        Err(ToolError::msg(reason))
                    }
                    Err(TurnError::EndsTheRun(error)) => {
                        let told = ToolError::msg(&error);
                        acting.progress().broken = Some(error);
                        Err(told)
                    }
                }
            }
        }))
    }

    fn action(&self, definition: &RecoveryActionDefinition) -> Arc<dyn Tool> {
        let tool = FunctionTool::builder(&definition.name, &definition.description)
            .input_schema(definition.schema_for_the_model());
        let definition = Arc::new(definition.clone());
        self.tool(tool, move |acting, inputs| {
            let definition = Arc::clone(&definition);
            async move { acting.perform(&definition, inputs).await }
        })
    }

    async fn finish(self, report: Value) -> Result<Vec<ToolResultContent>, TurnError> {
        self.progress().finished = Some(report);
        Ok(vec![ToolResultContent::text("The run is finished.")])
    }

    async fn alter_variable(self, inputs: Value) -> Result<Vec<ToolResultContent>, TurnError> {
        let name = inputs["name"].as_str().expect("a checked name is a text");
        let recovery = &self.0.recovery;
        let value = recovery
            .alter_variable(name, inputs["value"].clone())
            .map_err(TurnError::Unusable)?;
        Ok(vec![ToolResultContent::text(format!(
            "The Variable `{name}` is now {value}."
        ))])
    }

    async fn wait(self, inputs: Value) -> Result<Vec<ToolResultContent>, TurnError> {
        let seconds = inputs["seconds"]
            .as_f64()
            .expect("checked seconds are a number");
        let cancel = self.0.recovery.robot.cancel_signal();
        select! {
            () = task::sleep(Duration::from_secs_f64(seconds)) => {}
            () = cancel.cancelled() => {}
        }
        self.look_after(own_tools::WAIT).await
    }

    async fn perform(
        &self,
        definition: &RecoveryActionDefinition,
        model_inputs: Value,
    ) -> Result<Vec<ToolResultContent>, TurnError> {
        let seen = self.progress().seen.clone();
        let robot_inputs = definition
            .read_call(model_inputs.clone(), seen.grounding)
            .map_err(TurnError::Unusable)?;
        let mut action = create!(PerformedAction {
            agent_run_id: self.0.agent_run_id,
            name: &definition.name,
            model_inputs,
            robot_inputs: robot_inputs.clone(),
            observation_text: seen.text,
            screenshot: seen.screenshot,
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
        {
            let mut progress = self.progress();
            progress.actions.push(reported);
            progress.limits.count_action(worked == Some(true));
        }
        let performed = answered?;
        update!(action {
            worked,
            ended_at: Some(laravel::now()),
        })
        .await?;
        if !performed.worked {
            let reason = performed.error;
            return Err(TurnError::NotPerformed(
                reason.unwrap_or_else(|| "The Robot gave no reason".into()),
            ));
        }
        self.look_after(&definition.name).await
    }

    async fn look_after(&self, tool: &str) -> Result<Vec<ToolResultContent>, TurnError> {
        match self.observe().await {
            Ok(observation) if self.0.observation_tags => {
                let mut content = vec![ToolResultContent::text("<observation>")];
                content.extend(observation.into_content::<ToolResultContent>());
                content.push(ToolResultContent::text("</observation>"));
                Ok(content)
            }
            Ok(observation) => Ok(observation.into_content()),
            Err(RequestError::WrongAnswer(reason)) => Ok(vec![ToolResultContent::text(format!(
                "`{tool}` worked, but what the UI shows now is unknown: {reason}"
            ))]),
            Err(lost) => Err(lost.into()),
        }
    }

    async fn observe(&self) -> Result<Observation, RequestError> {
        self.progress().seen = Seen::default();
        let (observation, screenshot) = self.0.recovery.observe().await?;
        let image = observation.image.as_ref();
        self.progress().seen = Seen {
            text: observation.text.clone(),
            grounding: image.map(|image| Grounding::new(self.0.space, image.size)),
            screenshot,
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
        let outputs = self.0.outputs.as_ref();
        let own = [
            self.tool(own_tools::finished(outputs), Self::finish),
            self.tool(own_tools::alter_variable(), Self::alter_variable),
            self.tool(own_tools::wait(), Self::wait),
        ];
        Ok(actions.chain(own).collect())
    }

    fn register_hooks(&self, conversation: &strands::Agent) {
        RecordToolCalls::new(
            self.0.agent_run_id,
            own_tools::NAMES,
            &self.0.recovery.screenshots,
        )
        .register(conversation);
        CheckToolInputs::new(own_tools::NAMES).register(conversation);
        KeepNewestImages::new(self.0.max_images).register(conversation);
        conversation.add_hook_impl::<BeforeToolsEvent<'_>>(self.clone());
        conversation.add_hook_impl::<AfterToolsEvent<'_>>(self.clone());
        conversation.add_hook_impl::<AfterInvocationEvent<'_>>(self.clone());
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
        let mut report = progress.finished.take().unwrap_or_else(|| {
            let limit = progress.limits.reached();
            let limit = limit.expect("a run that isn't finished ends at a limit");
            let summary = format!("Stopped without calling `finished`: {limit}.");
            json!({"goal_reached": false, "summary": summary})
        });
        let arguments = report.as_object_mut().expect("checked arguments");
        for (name, _) in own_tools::declared(self.0.outputs.as_ref()) {
            arguments.entry(name).or_insert(Value::Null);
        }
        report["actions"] = std::mem::take(&mut progress.actions).into();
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
            RequestError::WrongAnswer(_) => Self::NotPerformed(error.to_string()),
            RequestError::Unanswered => Self::EndsTheRun(error.into()),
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
        let usable = std::mem::take(&mut progress.reply_was_usable);
        progress.limits.count_reply(usable);
        event.set_end_turn(progress.is_over());
        Ok(())
    }
}

#[strands::async_trait]
impl<'a> Hook<AfterInvocationEvent<'a>> for Acting {
    async fn handle(&self, event: &mut AfterInvocationEvent<'a>) -> Result<(), BoxError> {
        let mut progress = self.progress();
        if progress.is_over() || event.agent().cancel_signal().is_cancelled() {
            return Ok(());
        }
        progress.limits.count_reply(false);
        if !progress.is_over() {
            event.set_resume(
                "Nothing was performed: every reply must call one tool. Call `finished` if the \
                 work on the UI is over.",
            );
        }
        Ok(())
    }
}
