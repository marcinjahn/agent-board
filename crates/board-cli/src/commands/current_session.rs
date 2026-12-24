//! The current session: the session a board command runs in, unless `--session` names another.

use std::env;

use board_core::id::is_valid_id;
use clap::Args;

use crate::commands::Failure;
use crate::context::Context;
use crate::liveness;

/// The variable in which Claude Code gives every command the id of the session it runs in.
pub const ENVIRONMENT_ID: &str = "CLAUDE_CODE_SESSION_ID";

const OUTSIDE: &str = "this runs outside a session; --session <SID> names one";

/// The option that every command on the board of the current session has.
#[derive(Debug, Default, PartialEq, Eq, Args)]
pub struct SessionOption {
    /// Another session than the one this runs in
    #[arg(long = "session", value_name = "SID")]
    named: Option<String>,
}

impl SessionOption {
    /// The id of the session to act on: the one the option names, else `environment`, the value of
    /// [`ENVIRONMENT_ID`].
    ///
    /// # Errors
    ///
    /// Fails when the option names something that is no id, and outside a session, which an
    /// `environment` that is no id counts as.
    pub fn resolve(&self, environment: Option<&str>) -> Result<String, Failure> {
        match (self.named.as_deref(), environment) {
            (Some(named), _) if is_valid_id(named) => Ok(named.to_owned()),
            (Some(named), _) => Err(Failure::new(format!(
                "--session: {named:?} is not the id of a session"
            ))),
            (None, Some(current)) if is_valid_id(current) => Ok(current.to_owned()),
            (None, _) => Err(Failure::new(OUTSIDE)),
        }
    }
}

/// Keeps session `sid`, which a command acted on, shown as running, when it is the one the command
/// runs in. The Claude Code process the command runs under says nothing about another session.
pub fn keep_alive(ctx: &Context, sid: &str) {
    if env::var(ENVIRONMENT_ID).is_ok_and(|current| current == sid) {
        liveness::keep_alive(ctx, sid);
    }
}

/// Reads an argument that its command ignores. `clap` takes every argument after the first ignored
/// one as ignored too, so the option is refused there: the command would act on the wrong session.
///
/// # Errors
///
/// Fails for the option.
pub fn ignored_argument(value: &str) -> Result<String, &'static str> {
    if value == "--session" || value.starts_with("--session=") {
        Err("--session goes before the arguments that are ignored")
    } else {
        Ok(value.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(named: Option<&str>, environment: Option<&str>) -> Result<String, String> {
        SessionOption {
            named: named.map(str::to_owned),
        }
        .resolve(environment)
        .map_err(|failure| failure.to_string())
    }

    #[test]
    fn is_the_session_the_command_runs_in() {
        assert_eq!(resolve(None, Some("current")), Ok("current".to_owned()));
    }

    #[test]
    fn is_the_named_session_inside_another_one_and_outside() {
        for environment in [Some("current"), Some("not/an id"), None] {
            assert_eq!(
                resolve(Some("other"), environment),
                Ok("other".to_owned()),
                "{environment:?}"
            );
        }
    }

    #[test]
    fn is_missing_without_a_usable_id_in_the_environment() {
        for environment in [None, Some(""), Some("not/an id"), Some("..")] {
            assert_eq!(
                resolve(None, environment),
                Err("this runs outside a session; --session <SID> names one".to_owned()),
                "{environment:?}"
            );
        }
    }

    #[test]
    fn is_never_the_current_one_in_place_of_a_named_one_that_is_no_id() {
        for named in ["", "bad/sid", ".hidden"] {
            assert_eq!(
                resolve(Some(named), Some("current")),
                Err(format!("--session: {named:?} is not the id of a session"))
            );
        }
    }
}
