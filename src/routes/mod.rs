use laravel::auth::Authenticate;
use laravel::prelude::*;

mod home;
mod robot_keys;
pub mod run_outcomes;
mod sessions;

pub fn web(route: &mut Router) {
    sessions::routes(route);
    route.middleware(Authenticate).group(|route| {
        home::routes(route);
        robot_keys::routes(route);
        route.fallback(async || laravel::abort(404));
    });
}
