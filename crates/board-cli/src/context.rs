//! What every board command needs to know about where it runs.

use std::env;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use board_core::config::{ConfigError, Endpoint, SESSION_KEY_VARIABLE, control_socket_directory};
use board_session_host::socket_dir::SocketDirectory;
use ureq::http::HeaderValue;

use crate::checkout::Checkout;
use crate::service::{InvalidService, ServerControl, Systemctl};

/// The checkout of the running binary, the board server's endpoint, who runs that server, what
/// a session's requests to it are authorized with and where the control sockets are, read once at
/// process start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    pub checkout: Checkout,
    pub endpoint: Endpoint,
    pub control: ServerControl,
    pub systemctl: Systemctl,
    /// The `Authorization` of a session's requests to the board server, in a session that has a
    /// session key.
    pub authorization: Option<HeaderValue>,
    /// The directory of the control sockets, unless no runtime directory is set.
    pub control_sockets: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum ContextError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Service(#[from] InvalidService),
    #[error("cannot locate the running binary: {0}")]
    CurrentExe(#[source] io::Error),
}

impl Context {
    /// Reads the context from the process environment.
    ///
    /// # Errors
    ///
    /// Returns [`ContextError`] when the endpoint or the service is not configured correctly or the path of the
    /// running binary is unknown.
    pub fn from_env() -> Result<Self, ContextError> {
        Ok(Self {
            checkout: Checkout::from_current_exe().map_err(ContextError::CurrentExe)?,
            endpoint: Endpoint::from_env()?,
            control: ServerControl::from_env()?,
            systemctl: Systemctl::default(),
            authorization: env::var_os(SESSION_KEY_VARIABLE).and_then(|key| bearer(&key)),
            control_sockets: control_socket_directory(
                |name| env::var_os(name),
                env::home_dir().as_deref(),
            ),
        })
    }

    /// The socket of the owner's channel, whether or not a server has opened it.
    #[must_use]
    pub fn owners_channel(&self) -> Option<PathBuf> {
        let directory = SocketDirectory::new(self.control_sockets.clone()?);
        Some(directory.owners_channel_path(self.endpoint.port))
    }
}

/// The `Authorization` that carries `key`, whatever its form: judging it is up to the server.
/// `None` for an empty one and for one that no header can hold.
fn bearer(key: &OsStr) -> Option<HeaderValue> {
    if key.is_empty() {
        return None;
    }
    let mut value = HeaderValue::from_bytes(&[b"Bearer ", key.as_bytes()].concat()).ok()?;
    // Keeps the key out of every `Debug` form.
    value.set_sensitive(true);
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_key_of_any_form_is_sent_as_a_bearer_and_is_in_no_debug_form() {
        for key in ["abs_example", "example"] {
            let value = bearer(OsStr::new(key)).unwrap();

            assert!(value.as_bytes() == format!("Bearer {key}").as_bytes());
            assert!(!format!("{value:?}").contains("example"));
        }
    }

    #[test]
    fn an_empty_session_key_and_one_no_header_can_hold_are_not_sent() {
        for key in ["", "abs_a\nb", "abs_\0"] {
            assert!(bearer(OsStr::new(key)).is_none(), "{key:?}");
        }
    }
}
