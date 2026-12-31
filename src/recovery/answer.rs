use serde_json::{Value, json};

use super::hand_over::Refusal;
use super::live::{Conclusion, LiveRecovery};

pub const NORMAL_CLOSURE: u16 = 1000;
const UNSUPPORTED_DATA: u16 = 1003;
const INTERNAL_ERROR: u16 = 1011;

pub struct Answer {
    pub message: Value,
    pub claims_success: bool,
    pub close_code: u16,
    pub close_reason: &'static str,
}

impl Answer {
    pub fn done(live: &LiveRecovery, conclusion: Conclusion) -> Self {
        let claims_success = conclusion != Conclusion::NotRecovered;
        let process_finished = conclusion == Conclusion::ProcessFinished;
        let (task_id, loop_iteration) = match conclusion {
            Conclusion::ContinueFrom {
                task_id,
                loop_iteration,
            } => (Some(task_id), loop_iteration),
            Conclusion::ProcessFinished | Conclusion::NotRecovered => (None, Vec::new()),
        };
        Self {
            message: json!({
                "type": "done",
                "id": live.id,
                "content": {
                    "success": claims_success,
                    "process_finished": process_finished,
                    "continue_from_task_id": task_id,
                    "loop_iteration": loop_iteration,
                    "variables": live.variables(),
                }
            }),
            claims_success,
            close_code: NORMAL_CLOSURE,
            close_reason: "",
        }
    }
}

impl From<Refusal> for Answer {
    fn from(refusal: Refusal) -> Self {
        let (code, content, close_code) = match refusal {
            Refusal::UnsupportedContractVersion(content) => {
                ("UNSUPPORTED_CONTRACT_VERSION", content, UNSUPPORTED_DATA)
            }
            Refusal::InvalidPayload(content) => {
                ("INVALID_RECOVERY_PAYLOAD", content, UNSUPPORTED_DATA)
            }
            Refusal::NoRecoveryGraph => (
                "NO_AGENT_GRAPH",
                "No Recovery graph is enabled, so Reparo can't recover the run".into(),
                INTERNAL_ERROR,
            ),
            Refusal::ServerShutdown => (
                "INTERNAL_ERROR",
                "Reparo is shutting down, so it can't recover the run".into(),
                INTERNAL_ERROR,
            ),
            Refusal::Internal => (
                "INTERNAL_ERROR",
                "Reparo failed to recover the run".into(),
                INTERNAL_ERROR,
            ),
        };
        Self {
            message: json!({"type": "error", "code": code, "content": content}),
            claims_success: false,
            close_code,
            close_reason: code,
        }
    }
}
