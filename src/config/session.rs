use laravel::config::session::{Driver, Session};
use laravel::config::{self, Env};
use laravel::prelude::*;

#[config::section]
fn session(env: &Env) -> Session {
    Session {
        driver: Driver::Database,
        lifetime: 24.hours().into(),
        ..Session::from_env(env)
    }
}
