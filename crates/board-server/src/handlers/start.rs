//! Starting a session from the page, one start at a time and without the board-write lock, and
//! what the page asks about starting.

use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use board_core::board::Fields;
use board_core::config::WindowManager;
use board_core::notices::UNTITLED_SESSION;
use board_core::recent::RecentDirectories;
use board_core::start_location::{CageMode, StartLocation};
use board_desktop::placement::StartKind;
use board_session_host::socket_dir::{InvalidSessionName, SessionName, SocketDirectory};
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::error::Error;
use crate::handlers::pause::FROM;
use crate::pipeline::remote_text;
use crate::start::command::{Given, session_location};
use crate::start::{self, START_NOTICE, StartFailure, StartRequest, Started};
use crate::starting::RememberedStart;
use crate::state::{AppState, Locked};

/// The event of a session that was started, of an ended one that was started again, and of a deploy
/// hub that was started.
const STARTED: &str = "session_started";
const RESUMED: &str = "session_resumed";
const HUB_STARTED: &str = "deploy_hub_started";

pub(super) type EventFields = Vec<(&'static str, Value)>;

/// Starts the session the request asks for and answers with its name, once its window is open, if
/// it gets one, and it is up. The session's link to a board is not waited for.
pub(crate) async fn start(
    app: Arc<AppState>,
    body: Fields,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    let home = app.config.start.home.clone();
    let request =
        tokio::task::spawn_blocking(move || StartRequest::from_request(&body, home.as_deref()))
            .await??;
    // The start runs in a task of its own: a client that leaves drops this future, and the start
    // must still finish, hold the lock until then and be recorded.
    let started = tokio::spawn(run_and_record(Arc::clone(&app), request, remote, |_| {})).await??;
    Ok(reply(&app, &started).await)
}

/// What a request that started a session is answered: its name, and what to warn of its window.
pub(super) async fn reply(app: &Arc<AppState>, started: &Started) -> Value {
    let mut reply = json!({"name": started.name.as_str()});
    if started.window_notice().is_some() {
        let name = started.name.clone();
        let title = app.with_lock(move |locked| title_of(locked, &name)).await;
        // The session runs, so a board that cannot be read must not make the start a failed one.
        let title = title.unwrap_or_else(|error| {
            tracing::warn!("cannot read the title of session {}: {error}", started.name);
            None
        });
        reply["warning"] = started
            .warning(title.as_deref().unwrap_or(UNTITLED_SESSION))
            .into();
    }
    reply
}

/// The title the board shows for the live session linked to the session host `name`.
fn title_of(locked: &mut Locked<'_>, name: &SessionName) -> Result<Option<String>, Error> {
    let session = locked.linked_session(name)?;
    Ok(session.and_then(|session| locked.displayed_title(&session.sid)))
}

/// Runs the start under the start lock, remembers it when it succeeded and records it, the lock
/// held until the record is written. `named` is told the session's name before its launcher runs.
pub(super) async fn run_and_record(
    app: Arc<AppState>,
    request: StartRequest,
    remote: Option<IpAddr>,
    named: impl FnOnce(&SessionName) + Send + 'static,
) -> Result<Started, Error> {
    let _start = app.starts.lock().await;
    let (worker, requested) = (Arc::clone(&app), request.clone());
    let started = tokio::task::spawn_blocking(move || {
        let prepared = start::prepare(&worker, &requested)?;
        let started = start::run(&worker, &prepared, &requested, named)?;
        if matches!(requested.given, Given::Nothing | Given::Prompt(_)) {
            remember_recent(&worker.config.state_dir, &requested.directory);
        }
        Ok::<_, StartFailure>(started)
    })
    .await?
    .inspect_err(|failure| match &request.given {
        // Its failure may name its directory, and the hub's line on the page says it.
        Given::Hub { .. } => tracing::warn!("cannot start a deploy hub"),
        Given::Nothing | Given::Prompt(_) | Given::Conversation { .. } => {
            tracing::warn!("cannot start a session in {}: {failure}", request.directory);
        }
    })?;
    remember_start(&app, &started, &request);
    let (event, fields) = event(&started, &request, remote);
    record(&app, event, fields).await;
    Ok(started)
}

/// Remembers the start with the identity of its session host. A start without one is not
/// remembered.
fn remember_start(app: &AppState, started: &Started, request: &StartRequest) {
    let Some(identity) = started.identity else {
        tracing::warn!(
            "the session host that answers as {} did not say that it is the one of this start, so \
             the start is not remembered",
            started.name
        );
        return;
    };
    app.starting.remember(
        started.name.clone(),
        RememberedStart {
            identity,
            location: session_location(request.location),
            directory: request.directory.clone(),
            window_notice: started.window_notice(),
            without_window: started.window.is_none(),
        },
    );
}

/// Adds the directory, which the user chose, to the recent ones. A start that worked is not failed
/// for it.
fn remember_recent(state_dir: &Path, directory: &str) {
    if let Err(error) = RecentDirectories::remember(state_dir, directory) {
        tracing::warn!("cannot remember {directory} as a recent directory: {error}");
    }
}

/// Whether sessions can be started from here, with a window and without one, and what the page needs
/// to offer it. It checks what a start of either way would and takes no start lock, so it answers
/// while one is under way.
pub(crate) async fn signal(app: Arc<AppState>) -> Result<Value, Error> {
    Ok(tokio::task::spawn_blocking(move || signal_of(&app)).await?)
}

fn signal_of(app: &AppState) -> Value {
    let settings = &app.config.start;
    let outlook = match start::prepare_with_window(app) {
        Ok(prepared) => Outlook::of(prepared.window_manager(), prepared.start_kind()),
        Err(failure) => Outlook::unavailable(&failure),
    };
    let why_not_without_window = start::prepare_without_window(app)
        .err()
        .map(|failure| failure.to_string());
    json!({
        "available": outlook.reason.is_none(),
        "reason": outlook.reason,
        "windowManager": outlook.window_manager.map(WindowManager::as_str),
        "startNotice": outlook.notice,
        "openWindow": settings.open_window,
        "withoutWindow": {
            "available": why_not_without_window.is_none(),
            "reason": why_not_without_window,
        },
        "sessionOutput": settings.session_output,
        "locations": start::startable_locations(app),
        "cageModes": CageMode::ALL.map(CageMode::as_str),
        "defaultCageMode": CageMode::default().as_str(),
        "recentDirectories": RecentDirectories::read(&app.config.state_dir),
        "home": settings.home.as_deref().and_then(Path::to_str),
    })
}

/// What the start information says about starting now with a window.
#[derive(Debug, PartialEq, Eq)]
struct Outlook {
    /// Why a start is not available, `None` when it is.
    reason: Option<String>,
    /// The integration that opens the window, `None` when it was not found.
    window_manager: Option<WindowManager>,
    /// What the user should know before starting, `None` for an ordinary start.
    notice: Option<&'static str>,
}

impl Outlook {
    /// The outlook once the integration was found and the placement said what a start would be.
    fn of(window_manager: WindowManager, kind: Result<StartKind, StartFailure>) -> Self {
        let (reason, notice) = match kind {
            Ok(StartKind::Ordinary) => (None, None),
            Ok(StartKind::ScreensOff) => (None, Some(START_NOTICE)),
            Err(failure) => (Some(failure.to_string()), None),
        };
        Self {
            reason,
            window_manager: Some(window_manager),
            notice,
        }
    }

    /// The outlook of a start that cannot be prepared.
    fn unavailable(failure: &StartFailure) -> Self {
        Self {
            reason: Some(failure.to_string()),
            window_manager: None,
            notice: None,
        }
    }
}

/// The live session whose link names the session host `name`, the one written last when several
/// do, and whether the session host's control socket exists.
pub(crate) fn started_session(locked: &mut Locked<'_>, name: &str) -> Result<Value, Error> {
    let name: SessionName = name
        .parse()
        .map_err(|error: InvalidSessionName| Error::bad_request(error.to_string()))?;
    let session = locked.linked_session(&name)?;
    let running = locked
        .app()
        .config
        .control_sockets
        .clone()
        .map(SocketDirectory::new)
        .is_some_and(|sockets| sockets.socket_path(&name).exists());
    Ok(json!({
        "sid": session.as_ref().map(|session| &session.sid),
        "directory": session.as_ref().map(|session| &session.directory),
        "running": running,
    }))
}

/// Writes the event off the async workers.
pub(super) async fn record(app: &Arc<AppState>, event: &'static str, fields: EventFields) {
    let app = Arc::clone(app);
    let written = tokio::task::spawn_blocking(move || {
        app.events().record(Timestamp::now(), event, fields);
    })
    .await;
    if let Err(error) = written {
        tracing::warn!("cannot record the event {event}: {error}");
    }
}

/// The event of a start that worked, and its fields in the order the event log writes them.
fn event(
    started: &Started,
    request: &StartRequest,
    remote: Option<IpAddr>,
) -> (&'static str, EventFields) {
    let name = ("name", started.name.as_str().into());
    let location = (
        "location",
        session_location(request.location).to_string().into(),
    );
    let mode = match request.location {
        StartLocation::Cage(mode) => Some(("mode", mode.as_str().into())),
        StartLocation::Host => None,
    };
    let remote = remote.map(|remote| ("remote", remote_text(remote).into()));
    let directory = ("directory", request.directory.as_str().into());
    let (event, fields) = match &request.given {
        Given::Nothing => (
            STARTED,
            vec![Some(name), Some(location), Some(directory), mode],
        ),
        Given::Prompt(prompt) => {
            let prompt = ("prompt", prompt.as_str().into());
            (
                STARTED,
                vec![
                    Some(name),
                    Some(location),
                    Some(directory),
                    mode,
                    Some(prompt),
                ],
            )
        }
        Given::Conversation { sid, .. } => {
            let session = ("session", sid.as_str().into());
            let from = ("from", FROM.into());
            (
                RESUMED,
                vec![Some(session), Some(name), Some(location), mode, Some(from)],
            )
        }
        Given::Hub { .. } => (HUB_STARTED, vec![Some(name), Some(location), mode]),
    };
    (event, fields.into_iter().flatten().chain(remote).collect())
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use board_desktop::placement::{Placed, WindowManagerFailure};

    use super::*;
    use crate::start::id::StartId;

    fn started() -> Started {
        Started {
            name: "app".parse().unwrap(),
            window: Some(Placed::Unplaced.into()),
            identity: None,
        }
    }

    fn keys(fields: &[(&'static str, Value)]) -> Vec<&'static str> {
        fields.iter().map(|(key, _)| *key).collect()
    }

    #[test]
    fn a_host_start_records_no_mode_and_leaves_out_what_is_unknown() {
        let request = StartRequest {
            directory: "/work/app".to_owned(),
            location: StartLocation::Host,
            given: Given::Nothing,
            window: None,
        };

        let (event, fields) = event(&started(), &request, None);

        assert_eq!(event, "session_started");
        assert_eq!(keys(&fields), ["name", "location", "directory"]);
        assert_eq!(fields[1].1, "host");
    }

    #[test]
    fn a_cage_start_records_its_mode_prompt_and_caller() {
        let request = StartRequest {
            directory: "/work/app".to_owned(),
            location: StartLocation::Cage(CageMode::DontAsk),
            given: Given::Prompt("go".to_owned()),
            window: None,
        };
        let remote = Some(IpAddr::V6(Ipv6Addr::LOCALHOST));

        let (event, fields) = event(&started(), &request, remote);

        assert_eq!(event, "session_started");
        assert_eq!(
            fields,
            [
                ("name", json!("app")),
                ("location", json!("cage")),
                ("directory", json!("/work/app")),
                ("mode", json!("dont-ask")),
                ("prompt", json!("go")),
                ("remote", json!("::1")),
            ]
        );
    }

    #[test]
    fn a_start_of_a_deploy_hub_records_neither_its_directory_nor_its_prompt() {
        let request = StartRequest {
            directory: "/work/hub".to_owned(),
            location: StartLocation::Cage(CageMode::Auto),
            given: Given::Hub {
                prompt: "/deploy-hub".to_owned(),
                model: None,
                start: StartId::random().unwrap(),
            },
            window: Some(false),
        };
        let remote = Some(IpAddr::V6(Ipv6Addr::LOCALHOST));

        let (event, fields) = event(&started(), &request, remote);

        assert_eq!(event, "deploy_hub_started");
        assert_eq!(
            fields,
            [
                ("name", json!("app")),
                ("location", json!("cage")),
                ("mode", json!("auto")),
                ("remote", json!("::1")),
            ]
        );
    }

    #[test]
    fn an_ordinary_start_has_no_notice() {
        let outlook = Outlook::of(WindowManager::Umbriel, Ok(StartKind::Ordinary));

        assert_eq!(
            outlook,
            Outlook {
                reason: None,
                window_manager: Some(WindowManager::Umbriel),
                notice: None,
            }
        );
    }

    #[test]
    fn a_screens_off_start_is_available_with_the_notice() {
        let outlook = Outlook::of(WindowManager::Umbriel, Ok(StartKind::ScreensOff));

        assert_eq!(
            outlook,
            Outlook {
                reason: None,
                window_manager: Some(WindowManager::Umbriel),
                notice: Some(
                    "the monitors are powered off, so the session's window will get no workspace \
                     of its own; it will appear on the workspace a monitor shows when the \
                     monitors come on"
                ),
            }
        );
    }

    #[test]
    fn a_window_manager_that_cannot_say_what_a_start_would_be_makes_it_unavailable() {
        let failures = [
            (
                WindowManagerFailure::NotAnswering("umbriel's outputs are not a list".to_owned()),
                "the window manager does not answer: umbriel's outputs are not a list",
            ),
            (
                WindowManagerFailure::Unreachable("error: cannot find umbriel socket".to_owned()),
                "the window manager cannot be reached: error: cannot find umbriel socket",
            ),
            (
                WindowManagerFailure::Refused {
                    request: "umbriel outputs --json".to_owned(),
                    words: "error: no".to_owned(),
                },
                "the window manager refused `umbriel outputs --json`: error: no",
            ),
        ];

        for (failure, reason) in failures {
            let outlook = Outlook::of(
                WindowManager::Umbriel,
                Err(StartFailure::WindowManager(failure)),
            );

            assert_eq!(
                outlook,
                Outlook {
                    reason: Some(reason.to_owned()),
                    window_manager: Some(WindowManager::Umbriel),
                    notice: None,
                }
            );
        }
    }

    #[test]
    fn a_start_that_cannot_be_prepared_names_no_integration_and_has_no_notice() {
        let outlook = Outlook::unavailable(&StartFailure::NoLauncher);

        assert_eq!(
            outlook,
            Outlook {
                reason: Some("the board server does not know where its launcher is".to_owned()),
                window_manager: None,
                notice: None,
            }
        );
    }
}
