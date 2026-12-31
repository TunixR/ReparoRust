use std::future::pending;
use std::sync::OnceLock;

use laravel::Application;
use laravel::console::{Console, Shutdown, command};
use laravel::container::singleton;
use tokio::net::TcpListener;

use crate::tools::registry;
use crate::traces::unfinished;

#[derive(Default)]
pub struct ServerShutdown(OnceLock<Shutdown>);

impl ServerShutdown {
    pub async fn begun(&self) {
        match self.0.get() {
            Some(shutdown) => shutdown.wait().await,
            None => pending().await,
        }
    }
}

#[singleton]
async fn server_shutdown() -> laravel::Result<ServerShutdown> {
    Ok(ServerShutdown::default())
}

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
    console: &mut Console,
) -> laravel::Result<()> {
    let server = &app.config().server;
    let host = host.unwrap_or_else(|| server.host.clone());
    let port = port.unwrap_or(server.port);
    refuse_a_taken_address(&host, port).await?;
    before_serving().await?;
    let shutdown = app.resolve::<ServerShutdown>().await;
    let trapped = console.trap_shutdown()?;
    shutdown.0.get_or_init(|| trapped);
    app.clone().serve((host.as_str(), port)).await?;
    Ok(())
}

async fn refuse_a_taken_address(host: &str, port: u16) -> laravel::Result<()> {
    TcpListener::bind((host, port)).await?;
    Ok(())
}

pub async fn before_serving() -> laravel::Result<()> {
    registry::mirror().await?;
    unfinished::fail_every_run_left_running().await
}
