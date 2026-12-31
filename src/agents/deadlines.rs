use std::fmt;
use std::time::Duration;

use tokio::time::{Instant, timeout_at};

use crate::models::Graph;

pub struct Deadlines {
    started: Instant,
    recovery: Option<f64>,
    step: Option<f64>,
}

#[derive(Clone, Copy)]
pub struct Deadline(Option<(Instant, DeadlinePassed)>);

#[derive(Clone, Copy, Debug)]
pub enum DeadlinePassed {
    Recovery(f64),
    Step(f64),
}

impl Deadlines {
    pub fn start(graph: &Graph) -> Self {
        Self {
            started: Instant::now(),
            recovery: graph.run_timeout_seconds,
            step: graph.step_timeout_seconds,
        }
    }

    pub fn start_step(&self) -> laravel::Result<Deadline> {
        let step = self.step.map(|seconds| {
            let passed = DeadlinePassed::Step(seconds);
            (Instant::now(), seconds, passed)
        });
        let recovery = self.recovery.map(|seconds| {
            let passed = DeadlinePassed::Recovery(seconds);
            (self.started, seconds, passed)
        });
        let mut nearest = None;
        for (started, seconds, passed) in step.into_iter().chain(recovery) {
            let after = Duration::try_from_secs_f64(seconds)?;
            let Some(at) = started.checked_add(after) else {
                continue;
            };
            if nearest.is_none_or(|(nearest, _)| at < nearest) {
                nearest = Some((at, passed));
            }
        }
        Ok(Deadline(nearest))
    }
}

impl Deadline {
    pub async fn within<T>(
        &self,
        work: impl Future<Output = laravel::Result<T>>,
    ) -> laravel::Result<T> {
        let Some((at, passed)) = self.0 else {
            return work.await;
        };
        timeout_at(at, work).await.map_err(|_| passed)?
    }
}

impl fmt::Display for DeadlinePassed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Recovery(seconds) => write!(
                f,
                "The Recovery ran past its graph's deadline of {seconds} seconds"
            ),
            Self::Step(seconds) => {
                write!(f, "The step ran past its deadline of {seconds} seconds")
            }
        }
    }
}

impl std::error::Error for DeadlinePassed {}
