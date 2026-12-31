use laravel::prelude::*;

use crate::http::handlers::account;

pub fn routes(route: &mut Router) {
    route.get("/account", account::show);
    route.patch("/account", account::update);
    route.delete("/account", account::destroy);
}
