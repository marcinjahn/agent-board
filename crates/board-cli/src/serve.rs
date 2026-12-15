//! The `serve` command: the board server, run in the foreground.

use std::fs::{self, File, OpenOptions};
use std::future::IntoFuture;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use board_core::config::{Config, ConfigError};
use board_core::store::{Store, StoreError};
use board_server::App;
use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;
use tokio::net::{TcpListener, TcpSocket};
use tokio::runtime::Builder;

use crate::logging;

const LOCK_FILE: &str = "server.lock";

/// A board that was not written for this long is dropped at start-up.
const BOARD_MAX_AGE: Duration = Duration::from_hours(30 * 24);

const LISTEN_BACKLOG: u32 = 1024;

/// How long a stop request lets the server finish what is in flight. Requests that a watcher
/// holds open are not waited for; they are dropped with the process.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("cannot {action} {}: {source}", path.display())]
    StateDir {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error("another board server uses the state directory {}", state_dir.display())]
    StateDirInUse { state_dir: PathBuf },
    #[error("cannot listen on 127.0.0.1:{port}: {source}")]
    Listen { port: u16, source: io::Error },
    #[error(transparent)]
    CleanUp(#[from] StoreError),
    #[error("cannot start the runtime: {0}")]
    Runtime(#[source] io::Error),
    #[error("cannot serve: {0}")]
    Serve(#[source] io::Error),
    #[error("cannot write to the standard output: {0}")]
    Stdout(#[source] io::Error),
}

/// Runs the board server until it is asked to stop.
///
/// A signal is not handled here: SIGTERM and SIGINT end the process on the spot, and the kernel
/// releases the state directory lock with it.
///
/// # Errors
///
/// Returns [`ServeError`] when the server cannot start or stops serving.
pub fn run() -> Result<(), ServeError> {
    logging::init();
    let config = Config::from_env()?;
    // The lock comes before the bind: the port keeps apart only servers that listen on the same
    // one, and two servers on one state directory would overwrite each other's boards.
    let _state_lock = lock_state_dir(&config.state_dir)?;

    let runtime = Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(ServeError::Runtime)?;
    let served = runtime.block_on(serve(config));
    // Tasks still holding a request are dropped, and a blocking call in one of them is not
    // waited for either: the process is about to end.
    runtime.shutdown_background();
    served
}

/// Takes the lock that every board server holds on its state directory, and returns the file
/// that holds it until the process ends, however it ends.
///
/// This is a BSD `flock`, as the Python server takes it, so that a server of either kind
/// excludes the other.
fn lock_state_dir(state_dir: &Path) -> Result<File, ServeError> {
    let state_dir_error = |action, path: &Path| {
        let path = path.to_owned();
        move |source| ServeError::StateDir {
            action,
            path,
            source,
        }
    };
    fs::create_dir_all(state_dir).map_err(state_dir_error("create", state_dir))?;
    let lock_file = state_dir.join(LOCK_FILE);
    let holder = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&lock_file)
        .map_err(state_dir_error("open", &lock_file))?;
    match flock(&holder, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(holder),
        Err(Errno::WOULDBLOCK) => Err(ServeError::StateDirInUse {
            state_dir: state_dir.to_owned(),
        }),
        Err(error) => Err(state_dir_error("lock", &lock_file)(error.into())),
    }
}

fn listen(port: u16) -> io::Result<TcpListener> {
    let socket = TcpSocket::new_v4()?;
    socket.set_reuseaddr(true)?;
    socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    socket.listen(LISTEN_BACKLOG)
}

async fn serve(config: Config) -> Result<(), ServeError> {
    let port = config.port;
    let listener = listen(port).map_err(|source| ServeError::Listen { port, source })?;

    let store = Store::new(&config.state_dir);
    store.remove_unfinished_writes()?;
    store.remove_boards_older_than(BOARD_MAX_AGE)?;

    let app = App::new(config);
    let reminders = app.spawn_background();

    let mut stdout = io::stdout().lock();
    writeln!(stdout, "Session board: http://127.0.0.1:{port}/")
        .and_then(|()| stdout.flush())
        .map_err(ServeError::Stdout)?;
    drop(stdout);

    let stop = app.shutdown().clone();
    // The shutdown request cancels the token inside its handler, so serving stops accepting
    // only then and its reply is still sent. Held requests keep their connections open, which
    // a graceful shutdown waits for, so it is given a short time and then ended.
    let serving = axum::serve(listener, app.router())
        .with_graceful_shutdown(stop.clone().cancelled_owned())
        .into_future();
    tokio::select! {
        served = serving => served.map_err(ServeError::Serve)?,
        () = async {
            stop.cancelled().await;
            tokio::time::sleep(SHUTDOWN_GRACE).await;
        } => {}
    }

    if let Some(reminders) = reminders {
        // A reminder task that panicked has reported that already.
        let _ = reminders.await;
    }
    Ok(())
}
