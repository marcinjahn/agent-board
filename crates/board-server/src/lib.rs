//! The board's HTTP application.

mod activity;
mod addresses;
mod assets;
pub mod cleanup;
mod controllable;
mod ending;
mod error;
mod github;
mod handlers;
mod images;
mod initiative_readings;
mod moves;
mod name_check;
mod notify;
mod pipeline;
mod presence;
mod prompt_turns;
mod pull_request_refresh;
mod python;
mod reminders;
mod routes;
mod session_hosts;
mod start;
mod starting;
#[cfg(test)]
mod starting_fixture;
mod state;
mod terminal;
mod titles;
mod typed_delivery;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::http::HeaderValue;
use axum::http::header::CACHE_CONTROL;
use board_core::config::Config;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;

pub use crate::addresses::{AddressState, ListenStates};
pub use crate::github::{
    Checks, GithubSettings, NotRead, PrState, PullRequestReading, read_pull_request,
};
pub use crate::name_check::{NameCheckSettings, NameCheckSources};
use crate::notify::Notifier;
pub use crate::pull_request_refresh::PullRequestRefreshSettings;
pub use crate::start::StartTimings;
use crate::state::AppState;

const DEFAULT_NOTIFY_PROGRAM: &str = "notify-send";

/// What an [`App`] may be given besides its configuration.
struct Options {
    notify_program: OsString,
    name_check: NameCheckSettings,
    launcher: Option<PathBuf>,
    start_timings: StartTimings,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            notify_program: DEFAULT_NOTIFY_PROGRAM.into(),
            name_check: NameCheckSettings::default(),
            launcher: None,
            start_timings: StartTimings::default(),
        }
    }
}

/// The board server minus its socket: the service that answers every request, and the handle
/// that stops it.
#[derive(Clone)]
pub struct App {
    router: Router,
    state: Arc<AppState>,
    notifier: Notifier,
    pull_request_refresh: PullRequestRefreshSettings,
    shutdown: CancellationToken,
}

impl App {
    /// A board application over the state directory of the configuration, which answers requests
    /// for the host names of its port only.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self::build(config, Options::default())
    }

    /// As [`App::new`], with desktop notifications shown by `program` in place of the
    /// `notify-send` found on `PATH`.
    #[must_use]
    pub fn with_notify_program(config: Config, program: impl Into<OsString>) -> Self {
        Self::build(
            config,
            Options {
                notify_program: program.into(),
                ..Options::default()
            },
        )
    }

    /// As [`App::new`], with the name check asking as `settings` say.
    #[must_use]
    pub fn with_name_check(config: Config, settings: NameCheckSettings) -> Self {
        Self::build(
            config,
            Options {
                name_check: settings,
                ..Options::default()
            },
        )
    }

    /// As [`App::new`], starting sessions from the page with `launcher`, the checkout's
    /// `bin/session-board`. A server without one cannot start sessions.
    #[must_use]
    pub fn with_launcher(config: Config, launcher: impl Into<PathBuf>) -> Self {
        Self::with_start_timings(config, launcher, StartTimings::default())
    }

    /// As [`App::with_launcher`], with the waits of a start given by `timings`.
    #[must_use]
    pub fn with_start_timings(
        config: Config,
        launcher: impl Into<PathBuf>,
        timings: StartTimings,
    ) -> Self {
        Self::build(
            config,
            Options {
                launcher: Some(launcher.into()),
                start_timings: timings,
                ..Options::default()
            },
        )
    }

    fn build(config: Config, options: Options) -> Self {
        let shutdown = CancellationToken::new();
        let state = Arc::new(
            AppState::new(config, shutdown.clone(), options.name_check)
                .starting_with(options.launcher, options.start_timings),
        );
        let router = Router::new()
            .fallback(pipeline::handle)
            .with_state(Arc::clone(&state))
            .layer(RequestBodyLimitLayer::new(pipeline::MAX_BODY_BYTES))
            .layer(SetResponseHeaderLayer::if_not_present(
                CACHE_CONTROL,
                HeaderValue::from_static("no-store"),
            ));
        Self {
            router,
            state,
            notifier: Notifier::new(options.notify_program),
            pull_request_refresh: PullRequestRefreshSettings::default(),
            shutdown,
        }
    }

    /// The application with its pull requests refreshed as `settings` say, in place of every
    /// minute with the `gh` found on `PATH`.
    #[must_use]
    pub fn refreshing_pull_requests(mut self, settings: PullRequestRefreshSettings) -> Self {
        self.pull_request_refresh = settings;
        self
    }

    /// The service to serve, or to call in a test.
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// The record of which listen addresses are listening, which the code that binds the sockets
    /// updates.
    #[must_use]
    pub fn listen_states(&self) -> &ListenStates {
        &self.state.listen_states
    }

    /// Cancelled when `POST /api/shutdown` is answered, which asks the server to stop.
    #[must_use]
    pub const fn shutdown(&self) -> &CancellationToken {
        &self.shutdown
    }

    /// Finishes once the terminal relay of every page and every typed delivery has ended, at once
    /// when there is none. Once the shutdown handle is cancelled, each relay ends after closing
    /// its page as going away, each typed delivery after the message it is sending, and no new one
    /// starts.
    pub async fn connections_closed(&self) {
        self.state.page_relays.close();
        tokio::join!(
            self.state.page_relays.wait(),
            self.state.typed_deliveries.finished()
        );
    }

    /// Starts what the server does on its own, apart from answering requests: keeping the titles
    /// that Claude Code gives the sessions, keeping the state and checks of open pull requests,
    /// keeping the images directory within its limits, typing the input that is due into the
    /// sessions that take it that way, reminding the user of other input that nobody has picked up,
    /// unless the configuration turns that off, and checking that the local name is
    /// answered with the board's addresses, when the machine has a local name. They run on the
    /// current Tokio runtime until the shutdown handle is cancelled, and the handle returned
    /// finishes once all of them have.
    #[must_use]
    pub fn spawn_background(&self) -> Option<JoinHandle<()>> {
        let mut tasks = JoinSet::new();
        tasks.spawn(titles::keep_forever(
            Arc::clone(&self.state),
            self.shutdown.clone(),
        ));
        tasks.spawn(pull_request_refresh::refresh_forever(
            Arc::clone(&self.state),
            self.pull_request_refresh.clone(),
            self.shutdown.clone(),
        ));
        tasks.spawn(images::keep_bounded(
            Arc::clone(&self.state),
            self.shutdown.clone(),
        ));
        tasks.spawn(typed_delivery::resume(
            Arc::clone(&self.state),
            self.shutdown.clone(),
        ));
        tasks.spawn(reminders::check_forever(
            Arc::clone(&self.state),
            self.notifier.clone(),
            self.state.config.remind_after,
            self.shutdown.clone(),
        ));
        if self.state.config.listen.local_name().is_some() {
            tasks.spawn(name_check::schedule::run(
                Arc::clone(&self.state),
                self.shutdown.clone(),
            ));
        }
        Some(tokio::spawn(async move {
            let mut panicked = None;
            while let Some(finished) = tasks.join_next().await {
                if let Err(error) = finished
                    && error.is_panic()
                {
                    panicked.get_or_insert(error.into_panic());
                }
            }
            // Resuming does not run the panic hook again, so the panic is reported once, and the
            // handle fails as the task's own handle would.
            if let Some(payload) = panicked {
                std::panic::resume_unwind(payload);
            }
        }))
    }
}
