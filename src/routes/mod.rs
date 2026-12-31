use laravel::auth::Authenticate;
use laravel::prelude::*;

mod home;
mod models;
pub mod run_outcomes;
mod sessions;

pub fn web(route: &mut Router) {
    sessions::routes(route);
    route.middleware(Authenticate).group(|route| {
        home::routes(route);
        models::routes(route);
        route.fallback(async || laravel::abort(404));
    });
}
