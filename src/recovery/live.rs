use std::sync::{Mutex, PoisonError};

use laravel::str::Uuid;

use super::robot::RobotHandle;
use crate::gui_agent::action_definitions::RecoveryActionDefinition;
use crate::models::Recovery;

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
    conclusion: Mutex<Option<Conclusion>>,
}

impl LiveRecovery {
    pub fn new(recovery: &Recovery, robot: RobotHandle) -> Self {
        Self {
            id: recovery.id,
            process_model: recovery.process_model.clone(),
            recovery_actions: recovery.recovery_actions.0.clone(),
            robot,
            conclusion: Mutex::new(None),
        }
    }

    pub fn conclude(&self, conclusion: Conclusion) {
        *self
            .conclusion
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(conclusion);
    }

    pub fn conclusion(&self) -> Option<Conclusion> {
        self.conclusion
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}
