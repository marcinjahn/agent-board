//! The board's HTTP application.

mod assets;
mod error;
mod handlers;
mod pipeline;
mod presence;
mod python;
mod routes;
mod state;

use std::sync::Arc;

use axum::Router;
use axum::http::HeaderValue;
use axum::http::header::CACHE_CONTROL;
use board_core::config::Config;
use tokio_util::sync::CancellationToken;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::state::AppState;

/// The board server minus its socket: the service that answers every request, and the handle
/// that stops it.
#[derive(Clone)]
pub struct App {
    router: Router,
    shutdown: CancellationToken,
}

impl App {
    /// A board application over the state directory of the configuration, which answers requests
    /// for the host names of its port only.
    #[must_use]
    pub fn new(config: Config) -> Self {
        let shutdown = CancellationToken::new();
        let state = Arc::new(AppState::new(config, shutdown.clone()));
        let router = Router::new()
            .fallback(pipeline::handle)
            .with_state(state)
            .layer(RequestBodyLimitLayer::new(pipeline::MAX_BODY_BYTES))
            .layer(SetResponseHeaderLayer::overriding(
                CACHE_CONTROL,
                HeaderValue::from_static("no-store"),
            ));
        Self { router, shutdown }
    }

    /// The service to serve, or to call in a test.
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// Cancelled when `POST /api/shutdown` is answered, which asks the server to stop.
    #[must_use]
    pub const fn shutdown(&self) -> &CancellationToken {
        &self.shutdown
    }
}
