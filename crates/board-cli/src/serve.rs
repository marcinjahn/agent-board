//! The `serve` command: the board server, run in the foreground.

use std::collections::BTreeSet;
use std::future::IntoFuture;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use axum::Extension;
use board_core::config::{Config, ConfigError, XDG_RUNTIME_DIR_VARIABLE};
use board_core::settings::OldNameUsed;
use board_core::store::{Store, StoreError};
use board_server::cleanup::{
    Criteria, Directories, Entry, Extent, UnreadableDirectory, ask_session_hosts, gather,
    paused_kept_line, remove, select,
};
use board_server::{App, MachineSettings, OwnersChannel};
use board_session_host::socket_dir::SocketDirectory;
use tokio::runtime::Builder;

use crate::checkout::Checkout;
use crate::logging;
use crate::owners_channel::{OwnersChannelError, OwnersChannelListener};
use crate::refusing_listener::{RefusingListener, with_peer_address};
use crate::sockets;
use crate::state_lock::{self, StateLockError};

/// A dead session whose board was not written for this long is dropped at start-up.
const BOARD_MAX_AGE: Duration = Duration::from_hours(30 * 24);

/// How long a stop request lets the server finish what is in flight. Requests that take
/// longer are not waited for; they are dropped with the process.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

/// How long a stop request waits for the open pages to be closed and for the typed deliveries
/// under way: the page's closing frame and what still waits for the session host may take up to a
/// second each, side by side.
const CONNECTIONS_CLOSE_DRAIN: Duration = Duration::from_secs(2);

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
    OwnersChannel(#[from] OwnersChannelError),
    #[error(transparent)]
    CleanUp(#[from] StoreError),
    #[error(transparent)]
    OldSessions(#[from] UnreadableDirectory),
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
    let (config, old_names_used) = Config::from_env()?;
    for OldNameUsed { old, new } in old_names_used {
        tracing::warn!("{old} is the old name of the setting {new}: rename it where it is set");
    }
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

/// The owner's channel, or `None` when there is no runtime directory to hold it.
async fn open_owners_channel(
    config: &Config,
) -> Result<Option<OwnersChannelListener>, OwnersChannelError> {
    let directory = config.control_sockets.as_deref().filter(|directory| {
        let runtime = directory.parent();
        !runtime.is_some_and(|runtime| matches!(runtime.try_exists(), Ok(false)))
    });
    let Some(directory) = directory else {
        tracing::warn!(
            "no owner's channel: neither AGENT_BOARD_RUNTIME_DIR nor XDG_RUNTIME_DIR names a directory that exists, so `agent-board cleanup`, `pair`, `devices` and `callers` cannot work while this server runs"
        );
        return Ok(None);
    };
    let directory = SocketDirectory::new(directory.to_owned());
    OwnersChannelListener::open(&directory, config.port)
        .await
        .map(Some)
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
    // It comes after the bind, so that of two servers started on one port only one gets here.
    let channel = open_owners_channel(&config).await?;
    for address in config.listen.refused() {
        tracing::warn!(
            "not serving {address}: it is a public address; set AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES=1 to serve public addresses"
        );
    }
    if refusal.is_lifted() {
        tracing::warn!(
            "public addresses are allowed (AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES): the board may be reachable from the internet, with no authentication"
        );
    }

    if let Some(adjustment) = config.usage.adjustment.filter(|_| config.usage.enabled) {
        tracing::warn!(
            "AGENT_BOARD_USAGE_REFRESH_MINUTES: reading usage every {} minutes, as {}",
            config.usage.refresh.as_secs() / 60,
            adjustment.reason()
        );
    }

    let store = Store::new(&config.state_dir);
    store.remove_unfinished_writes()?;
    remove_old_sessions(&config).await?;
    store.remove_bare_boards();

    let app = match Checkout::from_current_exe() {
        Ok(checkout) => App::with_launcher(config, checkout.agent_board()),
        Err(error) => {
            tracing::warn!("cannot start sessions from the page: cannot find this binary: {error}");
            App::new(config)
        }
    };
    // A cage knows this variable alone, so the board's own directory settings have no say in it.
    let runtime_directory = std::env::var_os(XDG_RUNTIME_DIR_VARIABLE)
        .map(PathBuf::from)
        .filter(|directory| directory.is_absolute());
    let app = app.reading_machine_with(MachineSettings {
        runtime_directory,
        ..MachineSettings::default()
    });
    let background = app.spawn_background();
    for address in extra {
        sockets::serve_extra(&app, address, port, refusal);
    }

    let mut stdout = io::stdout().lock();
    writeln!(stdout, "agent-board: http://127.0.0.1:{port}/")
        .and_then(|()| stdout.flush())
        .map_err(ServeError::Stdout)?;
    drop(stdout);

    let stop = app.shutdown().clone();
    // The shutdown request cancels the token inside its handler, so serving stops accepting
    // only then and its reply is still sent. A graceful shutdown waits for every request, however
    // slow, so it is given a short time and then ended.
    let over_port = axum::serve(
        RefusingListener::new(listener, refusal),
        with_peer_address(app.router()),
    )
    .with_graceful_shutdown(stop.clone().cancelled_owned())
    .into_future();
    let over_channel = async {
        let Some(channel) = channel else {
            return Ok(());
        };
        axum::serve(channel, app.router().layer(Extension(OwnersChannel)))
            .with_graceful_shutdown(stop.clone().cancelled_owned())
            .await
    };
    tokio::select! {
        served = async { tokio::try_join!(over_port, over_channel) } => {
            served.map_err(ServeError::Serve)?;
        }
        () = async {
            stop.cancelled().await;
            tokio::time::sleep(SHUTDOWN_GRACE).await;
        } => {}
    }
    // A page's WebSocket does not hold the graceful shutdown, and the runtime is shut down right
    // after this returns: a page whose closing frame was not yet written would only see its
    // connection drop, and a message that was being sent would not reach its session.
    let _ = tokio::time::timeout(CONNECTIONS_CLOSE_DRAIN, app.connections_closed()).await;

    if let Some(background) = background {
        // A background task that panicked has reported that already.
        let _ = background.await;
    }
    Ok(())
}

/// Removes what is kept for the sessions that are dead and older than [`BOARD_MAX_AGE`]. A
/// session that cannot be removed is logged and does not keep the others.
async fn remove_old_sessions(config: &Config) -> Result<(), UnreadableDirectory> {
    let directories = Directories::open(&config.state_dir, config.control_sockets.as_deref())?;
    let asked = ask_session_hosts(&directories).await;
    // No request has been served yet, so no start is remembered.
    let present = gather(&directories, asked, BTreeSet::new());
    let criteria = Criteria {
        older_than: BOARD_MAX_AGE,
        now: SystemTime::now(),
        extent: Extent::DeadSessionsOnly,
    };
    let selection = select(&directories, &criteria, &present)?;
    let ids = selection.entries().iter().map(Entry::id).collect();
    let outcome = remove(
        &directories,
        &selection,
        &ids,
        |_| false,
        |sid| tracing::info!("removed the old session {sid}"),
    );
    for failed in outcome.failed {
        tracing::warn!("cannot remove {}: {}", failed.id, failed.error);
    }
    if let Some(line) = paused_kept_line(selection.paused_kept()) {
        tracing::info!("{line}");
    }
    Ok(())
}
