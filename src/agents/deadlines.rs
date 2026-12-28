use std::fmt;
use std::time::{Duration, Instant};

use laravel::task;

use crate::models::Graph;

pub struct Deadlines {
    started: Instant,
    recovery: Option<f64>,
    step: Option<f64>,
}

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

    pub async fn within<T>(
        &self,
        work: impl Future<Output = laravel::Result<T>>,
    ) -> laravel::Result<T> {
        let Some((seconds, passed)) = self.next() else {
            return work.await;
        };
        task::timeout(Duration::try_from_secs_f64(seconds)?, work)
            .await
            .map_err(|_| passed)?
    }

    fn next(&self) -> Option<(f64, DeadlinePassed)> {
        let step = self
            .step
            .map(|seconds| (seconds, DeadlinePassed::Step(seconds)));
        let recovery = self.recovery.map(|seconds| {
            let left = (seconds - self.started.elapsed().as_secs_f64()).max(0.0);
            (left, DeadlinePassed::Recovery(seconds))
        });
        step.into_iter()
            .chain(recovery)
            .min_by(|(left, _), (right, _)| left.total_cmp(right))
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
