use laravel::inertia::{self, Props, RootPage, props};
use laravel::prelude::*;
use laravel::view::Html;
use serde_json::json;

use crate::http::stopgaps;
use crate::models::User;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        Ok(props! {
            user => user.map(|user| json!({ "username": user.username })),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }

    fn root_view(&self, page: &RootPage<'_>) -> laravel::Result<Html> {
        stopgaps::render(page)
    }
}
