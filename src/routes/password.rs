use laravel::prelude::*;

use crate::http::handlers::password;
use crate::http::middleware::require_password_change;

pub fn routes(route: &mut Router) {
    route
        .without_middleware::<require_password_change>()
        .group(|route| {
            route.get("/account/password", password::edit);
            route.put("/account/password", password::update);
        });
}
