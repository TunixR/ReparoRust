use laravel::auth::Authenticate;
use laravel::prelude::*;

mod account;
mod home;
mod password;
pub mod run_outcomes;
mod sessions;

pub fn web(route: &mut Router) {
    sessions::routes(route);
    route.middleware(Authenticate).group(|route| {
        home::routes(route);
        account::routes(route);
        password::routes(route);
        route.fallback(async || laravel::abort(404));
    });
}
