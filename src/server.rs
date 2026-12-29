use laravel::Application;
use laravel::console::command;

use crate::tools::registry;

#[command(
    "serve",
    long_running,
    about = "Bring the records up to date, then serve the application"
)]
pub async fn serve(
    #[arg(
        long,
        value_name = "ADDRESS",
        help = "The address to listen on, instead of the server configuration's"
    )]
    host: Option<String>,
    #[arg(
        long,
        value_name = "PORT",
        help = "The port to listen on, instead of the server configuration's"
    )]
    port: Option<u16>,
    app: &Application,
) -> laravel::Result<()> {
    before_serving().await?;
    let server = &app.config().server;
    let host = host.unwrap_or_else(|| server.host.clone());
    let port = port.unwrap_or(server.port);
    app.clone().serve((host.as_str(), port)).await?;
    Ok(())
}

pub async fn before_serving() -> laravel::Result<()> {
    registry::mirror().await
}
