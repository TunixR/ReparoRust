use laravel::auth::RedirectIfAuthenticated;
use laravel::prelude::*;

use crate::http::handlers::sessions;
use crate::http::middleware::require_password_change;

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/sign-in", sessions::create);
        route.post("/sign-in", sessions::store);
    });
    route
        .post("/sign-out", sessions::destroy)
        .without_middleware::<require_password_change>();
}
