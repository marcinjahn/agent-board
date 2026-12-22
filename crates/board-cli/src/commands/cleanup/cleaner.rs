//! The two ways to what can be cleaned up: a running board server, or the same functions in this
//! process while no server can start.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{self, Path, PathBuf};
use std::time::{Duration, SystemTime};

use board_server::cleanup::{
    CleanupRequest, Criteria, Directories, Entry, Extent, Listing, RemovalReport, Selection,
    ask_session_hosts, gather, remove, select,
};
use board_session_host::client::{self, ClientError};
use serde::de::DeserializeOwned;

use super::Environment;
use crate::client::{Client, RequestError};
use crate::commands::Failure;
use crate::logging;
use crate::state_lock::{self, StateLockError};

/// How long a server may take to answer a listing or a removal.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Lists what can be cleaned up and removes of it.
pub(super) trait Cleaner {
    fn list(&mut self) -> Result<Listing, Failure>;

    /// Removes those of the entries `ids` that can still go.
    fn remove(&mut self, ids: &[String]) -> Result<RemovalReport, Failure>;

    /// Whether no board server can start for as long as this is kept.
    fn keeps_the_server_from_starting(&self) -> bool {
        false
    }
}

/// What the way to the entries is opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// Only to list, which must leave no trace.
    Look,
    /// To list and then remove what was listed.
    Remove,
}

/// The way to the entries that are at least `older_than` old: through the board server when one
/// answers, and in this process otherwise. A server is never started for it.
pub(super) fn open<'a>(
    environment: &'a Environment,
    older_than: Duration,
    purpose: Purpose,
) -> Result<Box<dyn Cleaner + 'a>, Failure> {
    let configured = &environment.board.endpoint.state_dir;
    let state_dir = path::absolute(configured)
        .map_err(|error| failure(&format!("cannot read {}: {error}", configured.display())))?;
    // Neither a server nor the lock is asked, as either would have something to say about a
    // directory that holds nothing.
    if fs::metadata(&state_dir).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
        return Ok(Box::new(NoStateDirectory));
    }
    let client = Client::new(&environment.board);
    if client.server_running() {
        return Ok(Box::new(Server {
            client,
            state_dir,
            older_than,
        }));
    }
    let port = environment.board.endpoint.port;
    let lock = match purpose {
        Purpose::Look => {
            if state_lock::is_held(&state_dir).map_err(|error| {
                failure(&format!(
                    "cannot tell whether a board server uses {}: {error}",
                    state_dir.display()
                ))
            })? {
                return Err(unanswered_lock(&state_dir, port));
            }
            None
        }
        Purpose::Remove => Some(
            state_lock::acquire(&state_dir).map_err(|error| match error {
                StateLockError::InUse { .. } => unanswered_lock(&state_dir, port),
                error @ StateLockError::StateDir { .. } => failure(&error.to_string()),
            })?,
        ),
    };
    Ok(Box::new(InProcess {
        state_dir,
        control_sockets: environment.control_sockets.as_deref(),
        older_than,
        lock,
    }))
}

fn failure(reason: &str) -> Failure {
    Failure::new(format!("cleanup: {reason}"))
}

fn unanswered_lock(state_dir: &Path, port: u16) -> Failure {
    failure(&format!(
        "nothing was removed: the lock of the state directory {} is held, but no board server \
         answers on port {port}",
        state_dir.display()
    ))
}

struct NoStateDirectory;

impl Cleaner for NoStateDirectory {
    fn list(&mut self) -> Result<Listing, Failure> {
        Ok(Listing {
            entries: Vec::new(),
            bytes: 0,
            unclear: Vec::new(),
        })
    }

    fn remove(&mut self, _ids: &[String]) -> Result<RemovalReport, Failure> {
        Ok(RemovalReport {
            removed: Vec::new(),
            bytes: 0,
            kept: Vec::new(),
            failed: Vec::new(),
        })
    }
}

struct Server<'a> {
    client: Client<'a>,
    state_dir: PathBuf,
    older_than: Duration,
}

impl Server<'_> {
    /// Sends the request, and says of a failure what it means for the entries: `unanswered`
    /// is what holds when no answer came.
    fn ask<T: DeserializeOwned>(
        &self,
        remove: Option<Vec<String>>,
        unanswered: &str,
    ) -> Result<T, Failure> {
        let request = CleanupRequest {
            state_dir: self.state_dir.clone(),
            older_than_seconds: self.older_than.as_secs(),
            remove,
        };
        let body = serde_json::to_string(&request)
            .map_err(|error| failure(&format!("cannot ask the board server: {error}")))?;
        let answer = self
            .client
            .post_without_starting("cleanup", &body, REQUEST_TIMEOUT)
            .map_err(|error| match error {
                RequestError::Rejected { status: 404, .. } => failure(
                    "nothing was removed: the board server is older than this command and \
                     cannot clean up; restart the board service and try again",
                ),
                RequestError::Rejected { message, .. } => {
                    failure(&format!("nothing was removed: {message}"))
                }
                error => failure(&format!("{error}; {unanswered}")),
            })?;
        serde_json::from_str(&answer).map_err(|error| {
            failure(&format!(
                "cannot read the board server's answer: {error}; {unanswered}"
            ))
        })
    }
}

impl Cleaner for Server<'_> {
    fn list(&mut self) -> Result<Listing, Failure> {
        self.ask(None, "nothing was removed")
    }

    fn remove(&mut self, ids: &[String]) -> Result<RemovalReport, Failure> {
        self.ask(
            Some(ids.to_vec()),
            "some entries may have been removed: run 'session-board cleanup --dry-run' to see \
             what is left",
        )
    }
}

struct InProcess<'a> {
    state_dir: PathBuf,
    control_sockets: Option<&'a Path>,
    older_than: Duration,
    /// The lock of the state directory, held from before the listing until the end.
    lock: Option<File>,
}

impl InProcess<'_> {
    /// Selects as a server without any remembered start does, and hands the selection to `then`.
    /// What the library logs on the way is said on standard error.
    fn with_selection<T>(
        &self,
        then: impl FnOnce(&Directories, &Selection) -> T,
    ) -> Result<T, Failure> {
        tracing::subscriber::with_default(logging::of_command("cleanup"), || {
            let directories = Directories::open(&self.state_dir, self.control_sockets)
                .map_err(|error| failure(&error.to_string()))?;
            let asked =
                client::run(async { Ok::<_, ClientError>(ask_session_hosts(&directories).await) })
                    .map_err(|error| failure(&error.to_string()))?;
            let present = gather(&directories, asked, BTreeSet::new());
            let criteria = Criteria {
                older_than: self.older_than,
                now: SystemTime::now(),
                extent: Extent::Everything,
            };
            let selection = select(&directories, &criteria, &present)
                .map_err(|error| failure(&error.to_string()))?;
            Ok(then(&directories, &selection))
        })
    }
}

impl Cleaner for InProcess<'_> {
    fn list(&mut self) -> Result<Listing, Failure> {
        self.with_selection(|_, selection| Listing::from(selection))
    }

    fn remove(&mut self, ids: &[String]) -> Result<RemovalReport, Failure> {
        let listed: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        self.with_selection(|directories, selection| {
            let ids = selection
                .entries()
                .iter()
                .map(Entry::id)
                .filter(|id| listed.contains(id.as_str()))
                .collect();
            RemovalReport::from(&remove(directories, selection, &ids, |_| false, |_| {}))
        })
    }

    fn keeps_the_server_from_starting(&self) -> bool {
        self.lock.is_some()
    }
}
