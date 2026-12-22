//! The session registry kept in the state directory: one file per session that ties its board to
//! the terminal window the session runs in, which is how `toggle` finds the board of a window.

use std::env;
use std::fmt::Display;
use std::fs::{self, DirEntry};
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::time::SystemTime;

use board_core::procfs;
use board_core::state_directory::{SESSIONS, UNFINISHED_EXTENSION};
use board_core::time::format_seconds;
use jiff::Timestamp;
use serde_json::{Map, Value, json};

use crate::cage;
use crate::commands::Failure;
use crate::context::Context;

/// Registry files that were not written for more than this many whole days are removed.
const MAX_AGE_DAYS: u64 = 30;
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

const NO_HOST_PID: &str = "session-board: this cage was started by an agent-cage without AGENT_CAGE_HOST_PID, so the board shortcut cannot find this session; relaunch the cage and resume the session";

/// A host process that lives under the session's terminal window, which is how `toggle` finds the
/// window.
///
/// Outside a cage this is the session leader of the terminal this runs in, normally the shell
/// under the terminal window, which outlives a restart of Claude Code. Tool and hook commands may
/// have no terminal of their own, hence the walk up to the first ancestor that has one; without
/// any, `CLAUDE_PID` or else the parent process stands in.
///
/// Inside agent-cage the session's own processes hang off conmon and not off the terminal, so the
/// cage hands in its launcher's pid. A cage that does not has no terminal pid, which is printed.
#[must_use]
pub fn terminal_pid() -> Option<String> {
    if !cage::in_this_cage() {
        return session_leader_of_terminal()
            .or_else(|| env_text("CLAUDE_PID"))
            .or_else(|| procfs::parent(process::id()).map(|pid| pid.to_string()));
    }
    let host_pid = env_text("AGENT_CAGE_HOST_PID");
    if host_pid.is_none() {
        eprintln!("{NO_HOST_PID}");
    }
    host_pid
}

fn env_text(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn session_leader_of_terminal() -> Option<String> {
    session_leader_from(
        process::id(),
        procfs::has_controlling_terminal,
        procfs::session_id,
        procfs::parent,
    )
    .map(|id| id.to_string())
}

/// The session of the first process, from `start` up its ancestors, that has a controlling
/// terminal. A process that cannot be read ends the walk.
fn session_leader_from(
    start: u32,
    has_terminal: impl Fn(u32) -> Option<bool>,
    session: impl Fn(u32) -> Option<u32>,
    parent: impl Fn(u32) -> Option<u32>,
) -> Option<u32> {
    let mut pid = start;
    while pid > 1 {
        if has_terminal(pid)? {
            return session(pid);
        }
        pid = parent(pid)?;
    }
    None
}

/// The terminal pid as the JSON number it is recorded as; anything else is no terminal pid.
fn terminal_number() -> Option<Value> {
    terminal_pid()
        .and_then(|pid| serde_json::from_str::<Value>(&pid).ok())
        .filter(Value::is_number)
}

/// The registry file of session `sid`.
fn file(ctx: &Context, sid: &str) -> PathBuf {
    sessions_dir(ctx).join(format!("{sid}.json"))
}

/// The directory of the registry files.
pub(crate) fn sessions_dir(ctx: &Context) -> PathBuf {
    ctx.endpoint.state_dir.join(SESSIONS)
}

/// Whether session `sid` has a registry file.
#[must_use]
pub fn is_registered(ctx: &Context, sid: &str) -> bool {
    file(ctx, sid).is_file()
}

/// Ties the board of session `sid` to the terminal window the session runs in, and removes the
/// files of sessions that were not registered for a long time. The board works without it: only
/// the shortcut cannot find the session then, so a session with no terminal pid is left out.
///
/// # Errors
///
/// Fails when the registry cannot be written.
pub fn register(ctx: &Context, sid: &str) -> Result<(), Failure> {
    let Some(terminal_pid) = terminal_number() else {
        return Ok(());
    };
    let dir = sessions_dir(ctx);
    fs::create_dir_all(&dir).map_err(|error| cannot_write(&dir, &error))?;
    remove_stale(&dir);
    let path = file(ctx, sid);
    let session = json!({
        "sid": sid,
        "registered_at": now(),
        "terminal_pid": terminal_pid,
    });
    fs::write(&path, pretty(&session)).map_err(|error| cannot_write(&path, &error))
}

/// Ties the registered session `sid`, which keeps its id and its board when it is resumed, to the
/// terminal it runs in now. Every other field of its registry file is kept as it is.
///
/// # Errors
///
/// Fails when the registry file cannot be read, is not a JSON object, or cannot be written.
pub fn relink(ctx: &Context, sid: &str) -> Result<(), Failure> {
    let Some(terminal_pid) = terminal_number() else {
        return Ok(());
    };
    let path = file(ctx, sid);
    let text = fs::read_to_string(&path).map_err(|error| cannot_read(&path, &error))?;
    let mut session = match serde_json::from_str(&text) {
        Ok(Value::Object(fields)) => fields,
        Ok(Value::Null) => Map::new(),
        Ok(_) => return Err(cannot_read(&path, &"not a JSON object")),
        Err(error) => return Err(cannot_read(&path, &error)),
    };
    session.insert("registered_at".to_owned(), Value::String(now()));
    session.insert("terminal_pid".to_owned(), terminal_pid);

    // A rename keeps toggle from reading a file that is half written.
    let mut unfinished = path.clone().into_os_string();
    unfinished.push(format!(".{UNFINISHED_EXTENSION}"));
    let unfinished = PathBuf::from(unfinished);
    fs::write(&unfinished, pretty(&Value::Object(session)))
        .and_then(|()| fs::rename(&unfinished, &path))
        .map_err(|error| cannot_write(&path, &error))
}

fn now() -> String {
    format_seconds(Timestamp::now())
}

fn pretty(session: &Value) -> String {
    format!("{session:#}\n")
}

fn cannot_read(path: &Path, reason: &impl Display) -> Failure {
    Failure::new(format!("cannot read {}: {reason}", path.display()))
}

fn cannot_write(path: &Path, error: &io::Error) -> Failure {
    Failure::new(format!("cannot write {}: {error}", path.display()))
}

/// Removes the registry files in `dir` that are older than [`MAX_AGE_DAYS`] whole days.
fn remove_stale(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().as_encoded_bytes().ends_with(b".json") && is_stale(&entry, now) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn is_stale(entry: &DirEntry, now: SystemTime) -> bool {
    entry
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age.as_secs() / SECONDS_PER_DAY > MAX_AGE_DAYS)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// A process table of `(pid, (has a terminal, session, parent pid))`.
    struct Processes(HashMap<u32, (bool, u32, u32)>);

    impl Processes {
        fn session_leader(&self, start: u32) -> Option<u32> {
            session_leader_from(
                start,
                |pid| self.0.get(&pid).map(|&(terminal, ..)| terminal),
                |pid| self.0.get(&pid).map(|&(_, session, _)| session),
                |pid| self.0.get(&pid).map(|&(.., parent)| parent),
            )
        }
    }

    fn processes(table: &[(u32, bool, u32, u32)]) -> Processes {
        Processes(
            table
                .iter()
                .map(|&(pid, terminal, session, parent)| (pid, (terminal, session, parent)))
                .collect(),
        )
    }

    #[test]
    fn the_first_ancestor_with_a_terminal_names_the_session() {
        let table = processes(&[
            (50, false, 50, 40),
            (40, false, 40, 30),
            (30, true, 20, 20),
            (20, true, 10, 1),
        ]);

        assert_eq!(table.session_leader(50), Some(20));
        assert_eq!(table.session_leader(30), Some(20));
    }

    #[test]
    fn no_terminal_on_the_way_up_is_no_session() {
        let table = processes(&[(50, false, 50, 40), (40, false, 40, 1)]);

        assert_eq!(table.session_leader(50), None);
    }

    #[test]
    fn an_unreadable_process_ends_the_walk() {
        let table = processes(&[(50, false, 50, 40), (30, true, 30, 1)]);

        assert_eq!(table.session_leader(50), None);
    }
}
