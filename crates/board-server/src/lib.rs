//! The board's HTTP application.

mod addresses;
mod assets;
mod error;
mod handlers;
mod name_check;
mod notify;
mod pipeline;
mod presence;
mod python;
mod reminders;
mod routes;
mod state;

use std::ffi::OsString;
use std::sync::Arc;

use axum::Router;
use axum::http::HeaderValue;
use axum::http::header::CACHE_CONTROL;
use board_core::config::Config;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;

pub use crate::addresses::{AddressState, ListenStates};
use crate::notify::Notifier;
use crate::state::AppState;

/// The board server minus its socket: the service that answers every request, and the handle
/// that stops it.
#[derive(Clone)]
pub struct App {
    router: Router,
    state: Arc<AppState>,
    notifier: Notifier,
    shutdown: CancellationToken,
}

impl App {
    /// A board application over the state directory of the configuration, which answers requests
    /// for the host names of its port only.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self::with_notify_program(config, "notify-send")
    }

    /// As [`App::new`], with desktop notifications shown by `program` in place of the
    /// `notify-send` found on `PATH`.
    #[must_use]
    pub fn with_notify_program(config: Config, program: impl Into<OsString>) -> Self {
        let shutdown = CancellationToken::new();
        let state = Arc::new(AppState::new(config, shutdown.clone()));
        let router = Router::new()
            .fallback(pipeline::handle)
            .with_state(Arc::clone(&state))
            .layer(RequestBodyLimitLayer::new(pipeline::MAX_BODY_BYTES))
            .layer(SetResponseHeaderLayer::overriding(
                CACHE_CONTROL,
                HeaderValue::from_static("no-store"),
            ));
        Self {
            router,
            state,
            notifier: Notifier::new(program),
            shutdown,
        }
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

    /// Starts what the server does on its own, apart from answering requests: reminding the user
    /// of input that nobody has picked up, unless the configuration turns that off. It runs on
    /// the current Tokio runtime until the shutdown handle is cancelled, and the handle returned
    /// finishes then. `None` if there is nothing to run.
    #[must_use]
    pub fn spawn_background(&self) -> Option<JoinHandle<()>> {
        let remind_after = self.state.config.remind_after?;
        Some(tokio::spawn(reminders::remind_forever(
            Arc::clone(&self.state),
            self.notifier.clone(),
            remind_after,
            self.shutdown.clone(),
        )))
    }
}
