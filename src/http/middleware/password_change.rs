use laravel::auth::Auth;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::http::handlers::password;
use crate::models::User;

#[middleware]
pub async fn require_password_change(
    auth: Auth<User>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let flagged = auth
        .user()
        .await?
        .is_some_and(|user| user.must_change_password);
    if !flagged {
        return Ok(next.run(request).await);
    }
    if request.expects_json() {
        laravel::abort!(403, "Change your password first.");
    }
    Ok(redirect!(password::edit).into_response())
}
