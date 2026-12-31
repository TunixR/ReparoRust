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
        let step = ends_at(Instant::now(), self.step, DeadlinePassed::Step)?;
        let recovery = ends_at(self.started, self.recovery, DeadlinePassed::Recovery)?;
        let nearest = step.into_iter().chain(recovery).min_by_key(|(at, _)| *at);
        Ok(Deadline(nearest))
    }
}

fn ends_at(
    started: Instant,
    seconds: Option<f64>,
    passed: fn(f64) -> DeadlinePassed,
) -> laravel::Result<Option<(Instant, DeadlinePassed)>> {
    let Some(seconds) = seconds else {
        return Ok(None);
    };
    let at = started.checked_add(Duration::try_from_secs_f64(seconds)?);
    Ok(at.map(|at| (at, passed(seconds))))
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
