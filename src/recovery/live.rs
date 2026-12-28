use std::sync::{Mutex, PoisonError};

use laravel::str::Uuid;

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
    conclusion: Mutex<Option<Conclusion>>,
}

impl LiveRecovery {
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

impl From<&Recovery> for LiveRecovery {
    fn from(recovery: &Recovery) -> Self {
        Self {
            id: recovery.id,
            process_model: recovery.process_model.clone(),
            conclusion: Mutex::new(None),
        }
    }
}
