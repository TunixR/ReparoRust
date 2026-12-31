use laravel::prelude::*;

use crate::http::handlers::run_outcomes;

pub fn routes(route: &mut Router) {
    route.post("/recovery/report_result/{recovery_id}", run_outcomes::store);
}
