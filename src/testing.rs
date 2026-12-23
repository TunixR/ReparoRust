use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// The application under test. `#[laravel::test]` calls it.
pub fn create() -> Application {
    configure().create()
}

/// The application that ships, on a copy of the database where each test's transaction is rolled
/// back.
pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .refresh_database()
}
