use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model]
pub struct Graph {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    #[default]
    pub enabled: bool,
    #[default]
    pub is_recovery_graph: bool,
    pub max_steps: Option<i32>,
    pub run_timeout_seconds: Option<f64>,
    pub step_timeout_seconds: Option<f64>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Graph {
    pub async fn recovery_graph_is_enabled() -> laravel::Result<bool> {
        Self::query()
            .filter(Self::is_recovery_graph.eq(true) & Self::enabled.eq(true))
            .exists()
            .await
    }
}
