//! Starting a deploy hub when one is needed, and accepting the session that this brings.

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::time::Instant;

use crate::deploy_facts::{DID_NOT_COME_UP, HubSessions};
use crate::error::{Error, chain};
use crate::handlers::start;
use crate::hub_start::Attempt;
use crate::routes::Id;
use crate::start::ending::{self, Learned};
use crate::start::id::StartId;
use crate::start::{StartRequest, Started, canonical_directory};
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Why a hub is none whose session ended after it had registered.
const ENDED_UNDECLARED: &str = "it ended before it said that it is the hub";

/// Starts a deploy hub for the user at `remote`, unless one lives, comes up or waits to be accepted,
/// or none can be started. The start goes on in a task of its own and is not waited for.
pub(super) fn start_if_needed(
    app: &Arc<AppState>,
    locked: &Locked<'_>,
    remote: Option<IpAddr>,
) -> Result<(), Error> {
    if !HubSessions::look(locked).facts().may_start() {
        return Ok(());
    }
    let Some(directory) = app.config.start.deploy_hub.directory.clone() else {
        return Ok(());
    };
    let id = StartId::random().map_err(Error::StartId)?;
    if let Some(attempt) = app.hub_start().begin(id.clone()) {
        tokio::spawn(start_and_watch(
            Arc::clone(app),
            attempt,
            id,
            directory,
            remote,
        ));
    }
    Ok(())
}

/// Makes the session `sid`, which the server started as a hub, the accepted one. Its start is over
/// if it has said already that it is the hub.
pub(super) fn accept_started(app: &Arc<AppState>, locked: &mut Locked<'_>, sid: &Id) {
    let at = locked.at();
    locked.update_queue(|queue| queue.accept_started(sid.as_str(), at));
    if locked.deploy_queue().hub().is_some_and(|hub| hub.declared) {
        app.hub_start().forget();
    }
    typed_delivery::start(app, sid);
}

async fn start_and_watch(
    app: Arc<AppState>,
    attempt: Attempt,
    id: StartId,
    directory: PathBuf,
    remote: Option<IpAddr>,
) {
    let gives_up_at = Instant::now() + app.start_timings.hub_declaration;
    let started = match run(&app, id, directory, remote).await {
        Ok(started) => started,
        Err(NotStarted::Failed(reason)) => return attempt.fail(reason),
        Err(NotStarted::Broken(error)) => {
            tracing::warn!("cannot start a deploy hub:\n{}", chain(&error));
            return;
        }
    };
    let identity = started.identity;
    let accepting = Arc::clone(&app);
    let launched = app
        .with_lock(move |locked| {
            let registered = attempt.launched(identity);
            if let Some(sid) = registered.and_then(|sid| Id::parse(&sid)) {
                accept_started(&accepting, locked, &sid);
            }
            Ok(attempt)
        })
        .await;
    match launched {
        Ok(attempt) => watch(&app, attempt, &started, gives_up_at).await,
        Err(error) => tracing::warn!("cannot accept a deploy hub:\n{}", chain(&error)),
    }
}

/// Why no hub was started.
enum NotStarted {
    /// For the page: what a start fails for may name the directory or quote the program.
    Failed(String),
    /// By a fault of the server.
    Broken(Error),
}

async fn run(
    app: &Arc<AppState>,
    id: StartId,
    directory: PathBuf,
    remote: Option<IpAddr>,
) -> Result<Started, NotStarted> {
    let directory = tokio::task::spawn_blocking(move || canonical_directory(&directory))
        .await
        .map_err(|error| NotStarted::Broken(error.into()))?
        .map_err(|unusable| NotStarted::Failed(unusable.to_string()))?;
    let request = StartRequest::of_deploy_hub(directory, &app.config.start.deploy_hub, id);
    start::run_and_record(Arc::clone(app), request, remote, |_| {})
        .await
        .map_err(|error| match error {
            Error::Start(failure) => {
                NotStarted::Failed(ending::reason(&failure, Learned::WhileStarting))
            }
            error => NotStarted::Broken(error),
        })
}

/// Watches a start that worked until there is a hub, its session host is gone or its time is up.
async fn watch(app: &AppState, attempt: Attempt, started: &Started, gives_up_at: Instant) {
    let ask_every = app.start_timings.registration.ask_every;
    loop {
        tokio::select! {
            () = app.shutdown.cancelled() => return,
            () = tokio::time::sleep(ask_every) => {}
        }
        if !attempt.is_under_way() {
            return;
        }
        if let Some(identity) = started.identity
            && let Some(reason) = ending::why_gone(app, &started.name, identity).await
        {
            let reason = if attempt.has_registered() {
                ENDED_UNDECLARED.to_owned()
            } else {
                reason
            };
            return attempt.fail(reason);
        }
        if Instant::now() >= gives_up_at {
            return attempt.fail(DID_NOT_COME_UP.to_owned());
        }
    }
}
