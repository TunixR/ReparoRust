use std::net::{SocketAddr, TcpListener};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

use laravel::config::database::Source;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

use crate::provider::{Answer, Provider};
use crate::robot_gone::on_record;
use crate::support::{self, Backend, Robot};
use crate::ui::screenshot;

const APP_KEY: &str = "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

struct Installation {
    database: String,
    key: String,
    provider: Provider,
}

struct Server {
    process: Child,
    backend: Backend,
}

fn on_its_own_database(name: &'static str) -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
            let default = &config.database.default;
            let connection = config.database.connections.get_mut(default);
            let Source::Url(url) = &mut connection.expect("a connection").source else {
                panic!("DATABASE_URL gives the connection");
            };
            url.push('_');
            url.push_str(name);
        })
        .create()
}

impl Installation {
    async fn set_up(app: &Application) -> Self {
        let connection = &app.config().database.connections[&app.config().database.default];
        let Source::Url(database) = &connection.source else {
            panic!("DATABASE_URL gives the connection");
        };
        run(database, &["migrate:fresh", "--force"]);
        support::make_acting_graph("Repair the UI.").await;
        Self {
            database: database.clone(),
            key: run(database, &["robot-key:add", "invoices", "The first Robot"]),
            provider: Provider::serve_every_model().await,
        }
    }

    async fn serve(&self) -> Server {
        let free = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = free.local_addr().expect("the port's address");
        drop(free);
        let process = backend(&self.database)
            .args(["serve", "--port", &address.port().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the server starts");
        let server = Server {
            process,
            backend: Backend::at(address),
        };
        until_it_listens(address).await;
        server
    }

    async fn hand_over(&mut self, server: &Server) -> (Robot, Answer) {
        let mut robot = server.backend.open(&self.key).await;
        let payload = support::payload().to_string();
        robot.send(Message::text(payload)).await;
        robot.show(None, screenshot()).await;
        let (_, answer) = self.provider.request().await;
        (robot, answer)
    }
}

fn backend(database: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_reparo-backend"));
    command
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("DATABASE_URL", database)
        .env("APP_KEY", APP_KEY);
    command
}

fn run(database: &str, arguments: &[&str]) -> String {
    let done = backend(database).args(arguments).output().expect("it runs");
    assert!(done.status.success(), "{arguments:?}: {done:?}");
    let printed = String::from_utf8(done.stdout).expect("text");
    printed.trim().to_owned()
}

async fn until_it_listens(address: SocketAddr) {
    support::soon(async {
        while TcpStream::connect(address).await.is_err() {
            laravel::task::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
}

impl Server {
    fn terminate(&self) {
        let sent = Command::new("kill")
            .arg(self.process.id().to_string())
            .status();
        assert!(sent.expect("`kill` runs").success());
    }

    async fn stopped(&mut self) -> ExitStatus {
        support::soon(async {
            loop {
                if let Some(status) = self.process.try_wait().expect("its status") {
                    return status;
                }
                laravel::task::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn finished() -> Value {
    json!({"goal_reached": true, "summary": "Done."})
}

async fn graph_runs() -> laravel::Result<Value> {
    let runs = db::query!(
        "SELECT jsonb_agg(jsonb_build_array(status, failure_reason) ORDER BY started_at) \
         FROM graph_runs"
    )
    .scalar::<Value>()
    .await?;
    Ok(runs.expect("runs"))
}

fn shut_down() -> Application {
    on_its_own_database("shut_down")
}

#[laravel::test(app = shut_down)]
async fn a_shutdown_tells_every_robot_and_waits_for_the_recoveries_to_end(
    app: Application,
) -> laravel::Result<()> {
    let mut installation = Installation::set_up(&app).await;
    support::statements(
        "CREATE FUNCTION linger() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN PERFORM pg_sleep(1); RETURN NEW; END $$; \
         CREATE TRIGGER linger BEFORE UPDATE ON recoveries \
         FOR EACH ROW EXECUTE FUNCTION linger()"
            .into(),
    )
    .await;
    let mut server = installation.serve().await;
    let without_a_payload = server.backend.open(&installation.key).await;
    let (in_recovery, answer) = installation.hand_over(&server).await;

    server.terminate();

    for robot in [without_a_payload, in_recovery] {
        let ending = robot.ending().await;
        assert_eq!(
            ending.message,
            json!({
                "type": "error",
                "code": "INTERNAL_ERROR",
                "content": "Reparo is shutting down, so it can't recover the run"
            })
        );
        assert_eq!(ending.close_code, 1011);
    }
    answer.no_longer_awaited().await;
    assert!(server.stopped().await.success());
    let record = on_record().await?;
    let reason = "The backend was shut down before the Recovery ended";
    assert_eq!(record["statuses"], json!(["failed", "failed"]));
    assert_eq!(record["failure_reason"], reason);
    assert_eq!(record["step_error"], reason);
    assert_eq!(record["claimed_success"], false);
    assert_eq!(record["ended"], true);
    Ok(())
}

fn power_cut() -> Application {
    on_its_own_database("power_cut")
}

#[laravel::test(app = power_cut)]
async fn only_a_server_that_starts_fails_the_runs_that_the_last_one_left_running(
    app: Application,
) -> laravel::Result<()> {
    let mut installation = Installation::set_up(&app).await;
    let mut server = installation.serve().await;
    let (robot, answer) = installation.hand_over(&server).await;
    answer.call("finished", &finished());
    assert_eq!(robot.ending().await.message["type"], "done");
    let ended = graph_runs().await?[0].clone();
    let _in_recovery = installation.hand_over(&server).await;

    run(
        &installation.database,
        &["robot-key:add", "orders", "Another Robot"],
    );
    let taken = server.backend.address.port().to_string();
    let second = backend(&installation.database)
        .args(["serve", "--port", &taken])
        .output()?;
    assert!(!second.status.success());
    assert_eq!(graph_runs().await?, json!([ended, ["running", null]]));
    server.process.kill()?;
    server.stopped().await;
    assert_eq!(graph_runs().await?, json!([ended, ["running", null]]));

    let _server = installation.serve().await;

    let reason = "The backend stopped before the Recovery ended";
    assert_eq!(graph_runs().await?, json!([ended, ["failed", reason]]));
    let steps = db::query!(
        "SELECT jsonb_agg(jsonb_build_array(step_runs.status, error, \
             agent_runs.ended_at IS NOT NULL, claimed_success) ORDER BY step_runs.started_at) \
         FROM step_runs \
         JOIN agent_runs ON agent_runs.step_run_id = step_runs.id \
         JOIN recoveries ON recoveries.id = agent_runs.recovery_id"
    )
    .scalar::<Value>()
    .await?
    .expect("steps");
    assert_eq!(steps[0], json!(["completed", null, true, false]));
    assert_eq!(steps[1], json!(["failed", reason, true, false]));
    Ok(())
}

fn lost_writes() -> Application {
    on_its_own_database("lost_writes")
}

#[laravel::test(app = lost_writes)]
async fn a_write_lost_with_its_connection_is_tried_once_more(
    app: Application,
) -> laravel::Result<()> {
    let mut installation = Installation::set_up(&app).await;
    support::statements(
        "CREATE SEQUENCE writes; \
         CREATE FUNCTION lose_every_first_try() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN \
             IF nextval('writes') % 2 = 1 THEN \
                 PERFORM pg_terminate_backend(pg_backend_pid()); \
             END IF; \
             RETURN NEW; \
         END $$; \
         CREATE TRIGGER lose BEFORE INSERT OR UPDATE ON graph_runs \
         FOR EACH ROW EXECUTE FUNCTION lose_every_first_try()"
            .into(),
    )
    .await;
    let server = installation.serve().await;

    let (robot, answer) = installation.hand_over(&server).await;
    answer.call("finished", &finished());

    assert_eq!(robot.ending().await.message["type"], "done");
    assert_eq!(graph_runs().await?[0][0], "completed");
    assert_eq!(support::recoveries().await, 1);
    let tries = db::query!("SELECT last_value FROM writes")
        .scalar::<i64>()
        .await?;
    assert_eq!(tries, Some(6));
    Ok(())
}
