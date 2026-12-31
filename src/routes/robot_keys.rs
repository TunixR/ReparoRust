use laravel::prelude::*;
use laravel::routing::resource;

use crate::http::handlers::robot_keys;

pub fn routes(route: &mut Router) {
    resource!(robot_keys);
    route.post("/robot-keys/{robot_key}/enable", robot_keys::enable);
    route.post("/robot-keys/{robot_key}/disable", robot_keys::disable);
}
