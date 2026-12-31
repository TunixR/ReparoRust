use laravel::prelude::*;

use crate::http::handlers::models;

pub fn routes(route: &mut Router) {
    route.get("/models", models::index);
    route.post("/models", models::store);
    route.put("/models/{language_model}", models::update);
    route.delete("/models/{language_model}", models::destroy);
}
