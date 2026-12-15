//! What every board command needs to know about where it runs.

use std::io;

use board_core::config::{ConfigError, Endpoint};

use crate::checkout::Checkout;

/// The checkout of the running binary and the board server's endpoint, read once at process
/// start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    pub checkout: Checkout,
    pub endpoint: Endpoint,
}

#[derive(Debug, thiserror::Error)]
pub enum ContextError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("cannot locate the running binary: {0}")]
    CurrentExe(#[source] io::Error),
}

impl Context {
    /// Reads the context from the process environment.
    ///
    /// # Errors
    ///
    /// Returns [`ContextError`] when the endpoint is not configured correctly or the path of the
    /// running binary is unknown.
    pub fn from_env() -> Result<Self, ContextError> {
        Ok(Self {
            checkout: Checkout::from_current_exe().map_err(ContextError::CurrentExe)?,
            endpoint: Endpoint::from_env()?,
        })
    }
}
