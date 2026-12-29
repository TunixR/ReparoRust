use std::sync::Arc;

use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use strands::models::Model;

use crate::models::LanguageModel;
use crate::providers::clients::ModelClients;
pub use crate::tools::in_laravel::InLaravel;

pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .refresh_database()
}

struct OneClient(Arc<dyn Model>);

impl ModelClients for OneClient {
    fn client(&self, _model: &LanguageModel) -> laravel::Result<Arc<dyn Model>> {
        Ok(Arc::clone(&self.0))
    }
}

pub fn use_model(app: &Application, model: impl Model) {
    app.swap_as(Arc::new(OneClient(Arc::new(model))) as Arc<dyn ModelClients>);
}
