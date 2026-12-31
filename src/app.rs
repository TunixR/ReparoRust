use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia};

use crate::auth::accounts::{Accounts, PASSWORD_RULE};
use crate::http::middleware::HandleInertiaRequests;
use crate::{recovery, routes};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_services(|app| {
            app.instance(Accounts);
            app.instance(PASSWORD_RULE);
        })
        .with_auth(|auth, _| {
            auth.session::<Accounts>();
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
        .with_errors(|errors, _| {
            errors.dont_flash(["api_key"]);
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web)
                .routes(recovery::routes)
                .routes(routes::run_outcomes::routes)
                .health("/up");
        })
}
