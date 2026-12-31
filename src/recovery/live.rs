use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::str::Uuid;
use serde_json::{Map, Value};

use super::robot::{RequestError, RobotHandle};
use super::variables;
use crate::gui_agent::action_definitions::RecoveryActionDefinition;
use crate::gui_agent::observation::Observation;
use crate::models::Recovery;
use crate::traces::screenshots::{Screenshot, Screenshots};

#[derive(Clone, Debug, PartialEq)]
pub enum Conclusion {
    NotRecovered,
    ProcessFinished,
    ContinueFrom {
        task_id: String,
        loop_iteration: Vec<i64>,
    },
}

pub struct LiveRecovery {
    pub id: Uuid,
    pub process_model: String,
    pub recovery_actions: Vec<RecoveryActionDefinition>,
    pub robot: RobotHandle,
    pub screenshots: Arc<Screenshots>,
    variables: Mutex<Map<String, Value>>,
    conclusion: Mutex<Option<Conclusion>>,
}

impl LiveRecovery {
    pub fn new(recovery: &Recovery, robot: RobotHandle) -> Self {
        Self {
            id: recovery.id,
            process_model: recovery.process_model.clone(),
            recovery_actions: recovery.recovery_actions.0.clone(),
            screenshots: Arc::new(Screenshots::new(recovery.id, robot.cancel_signal())),
            robot,
            variables: Mutex::new(recovery.variables.0.clone()),
            conclusion: Mutex::new(None),
        }
    }

    pub async fn observe(&self) -> Result<(Observation, Option<Screenshot>), RequestError> {
        let observation = self.robot.observe().await?;
        let screenshot = match &observation.image {
            Some(image) => Some(self.screenshots.keep(image).await),
            None => None,
        };
        Ok((observation, screenshot))
    }

    pub fn variables(&self) -> Map<String, Value> {
        locked(&self.variables).clone()
    }

    pub fn alter_variable(&self, name: &str, value: Value) -> Result<Value, String> {
        variables::alter(&mut locked(&self.variables), name, value)
    }

    pub fn conclude(&self, conclusion: Conclusion) {
        *locked(&self.conclusion) = Some(conclusion);
    }

    pub fn conclusion(&self) -> Option<Conclusion> {
        locked(&self.conclusion).clone()
    }
}

fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
