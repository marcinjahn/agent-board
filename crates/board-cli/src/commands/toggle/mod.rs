//! The `toggle` command: opening or closing the board of the session in view.

pub mod browser;
pub mod layout;
pub mod umbriel;
pub mod view;

use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use serde_json::Value;

use self::browser::OpenError;
use self::umbriel::{Umbriel, jq_text};
use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;

/// Closes the board windows in view and gives their terminals their width back. Otherwise opens
/// the board of the session in view, in the board's own browser, beside its narrowed terminal.
///
/// # Errors
///
/// Fails when the window manager does, when the board server does not start, or when the board
/// cannot be opened.
pub fn run(ctx: &Context) -> Result<ExitCode, Failure> {
    let umbriel = Umbriel::default();
    let state_dir = ctx.endpoint.state_dir.as_path();
    let windows = view::windows_in_view(&umbriel).map_err(failure)?;

    let boards = browser::board_window_ids(&windows, &browser::app_id());
    if !boards.is_empty() {
        for id in boards {
            umbriel
                .msg(["window-close", id.as_str()])
                .map_err(failure)?;
        }
        layout::restore_terminals(&umbriel, state_dir, &windows).map_err(failure)?;
        return Ok(ExitCode::SUCCESS);
    }

    let Some((terminal, session_file)) = view::session_in_view(ctx, &windows) else {
        notify("No Claude Code session in view has a board. Run /board in one.");
        return Ok(ExitCode::SUCCESS);
    };
    if Client::new(ctx).ensure_server().is_err() {
        notify(&format!(
            "The board server did not start. See {}.",
            state_dir.join("server.log").display()
        ));
        return Err(Failure::silent(1));
    }
    layout::make_room_beside(&umbriel, state_dir, &terminal, &windows).map_err(failure)?;
    match browser::open_board(ctx, &umbriel, &session_id(&session_file)) {
        Ok(()) => Ok(ExitCode::SUCCESS),
        Err(OpenError::NoBrowser) => Err(Failure::silent(1)),
        Err(error) => Err(failure(error)),
    }
}

fn failure(error: impl std::error::Error) -> Failure {
    Failure::new(error.to_string())
}

/// The `sid` of a session file as `jq -r` prints it, or nothing when the file is not a session.
fn session_id(file: &Path) -> String {
    let session: Option<Value> = fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    match session {
        Some(Value::Object(session)) => jq_text(session.get("sid").unwrap_or(&Value::Null)),
        _ => String::new(),
    }
}

/// Tells the user something through the desktop's notifications. Failing to is no reason to fail
/// the toggle that has a reason to speak.
fn notify(message: &str) {
    let result = Command::new("notify-send")
        .args(["Session board", message])
        .stdin(Stdio::null())
        .status();
    if let Err(error) = result {
        tracing::debug!(%error, "cannot send a notification");
    }
}
