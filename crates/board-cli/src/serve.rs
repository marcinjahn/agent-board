//! The `serve` command: the board server, run in the foreground.

use std::future::IntoFuture;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::time::Duration;

use board_core::config::{Config, ConfigError};
use board_core::store::{Store, StoreError};
use board_server::App;
use tokio::runtime::Builder;

use crate::checkout::Checkout;
use crate::logging;
use crate::refusing_listener::{RefusingListener, with_peer_address};
use crate::sockets;
use crate::state_lock::{self, StateLockError};

/// A board that was not written for this long is dropped at start-up.
const BOARD_MAX_AGE: Duration = Duration::from_hours(30 * 24);

/// How long a stop request lets the server finish what is in flight. Requests that a watcher
/// holds open are not waited for; they are dropped with the process.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

/// How long a stop request waits for the open pages to be closed: the page's closing frame and
/// what still waits for the session host may take up to a second each.
const PAGE_CLOSE_DRAIN: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    StateLock(#[from] StateLockError),
    #[error("cannot listen on {address}: {source}")]
    Listen {
        address: SocketAddr,
        source: io::Error,
    },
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
    // one, and two servers on one state directory would overwrite each other's boards. It is a
    // BSD `flock` so that the Python server, which takes the same one, excludes this one too.
    let _state_lock = state_lock::acquire(&config.state_dir)?;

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

async fn serve(config: Config) -> Result<(), ServeError> {
    let port = config.port;
    let primary = config.listen.primary();
    let extra = config.listen.extra();
    let refusal = config.listen.refusal();
    let listener = sockets::bind(primary, port).map_err(|source| ServeError::Listen {
        address: SocketAddr::new(primary, port),
        source,
    })?;
    for address in config.listen.refused() {
        tracing::warn!(
            "not serving {address}: it is a public address; set SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES=1 to serve public addresses"
        );
    }
    if refusal.is_lifted() {
        tracing::warn!(
            "public addresses are allowed (SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES): the board may be reachable from the internet, with no authentication"
        );
    }

    let store = Store::new(&config.state_dir);
    store.remove_unfinished_writes()?;
    store.remove_boards_older_than(BOARD_MAX_AGE)?;
    store.remove_bare_boards();

    let app = match Checkout::from_current_exe() {
        Ok(checkout) => App::with_launcher(config, checkout.session_board()),
        Err(error) => {
            tracing::warn!("cannot start sessions from the page: cannot find this binary: {error}");
            App::new(config)
        }
    };
    let background = app.spawn_background();
    for address in extra {
        sockets::serve_extra(&app, address, port, refusal);
    }

    let mut stdout = io::stdout().lock();
    writeln!(stdout, "Session board: http://127.0.0.1:{port}/")
        .and_then(|()| stdout.flush())
        .map_err(ServeError::Stdout)?;
    drop(stdout);

    let stop = app.shutdown().clone();
    // The shutdown request cancels the token inside its handler, so serving stops accepting
    // only then and its reply is still sent. Held requests keep their connections open, which
    // a graceful shutdown waits for, so it is given a short time and then ended.
    let serving = axum::serve(
        RefusingListener::new(listener, refusal),
        with_peer_address(app.router()),
    )
    .with_graceful_shutdown(stop.clone().cancelled_owned())
    .into_future();
    tokio::select! {
        served = serving => served.map_err(ServeError::Serve)?,
        () = async {
            stop.cancelled().await;
            tokio::time::sleep(SHUTDOWN_GRACE).await;
        } => {}
    }
    // A page's WebSocket does not hold the graceful shutdown, and the runtime is shut down right
    // after this returns: a page whose closing frame was not yet written would only see its
    // connection drop.
    let _ = tokio::time::timeout(PAGE_CLOSE_DRAIN, app.pages_closed()).await;

    if let Some(background) = background {
        // A background task that panicked has reported that already.
        let _ = background.await;
    }
    Ok(())
}
