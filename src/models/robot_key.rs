use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model]
pub struct RobotKey {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    #[serde(skip)]
    pub digest: String,
    pub last_four: String,
    #[default]
    pub enabled: bool,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
