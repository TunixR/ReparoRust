use laravel::Application;
use laravel::foundation::ApplicationBuilder;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_routing(|routing, _| {
            routing
                .routes(crate::recovery::routes)
                .routes(crate::routes::run_outcomes::routes)
                .health("/up");
        })
}
