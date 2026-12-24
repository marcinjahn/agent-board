//! The `watch` command: waiting for what the user hands back.
//!
//! The watcher ends as soon as the user hands something back or requests a deployment, with one
//! line per item. The server holds the watcher's request open until then. Starting a watcher ends
//! any older one of the session, which then says so in its one line of output.
//!
//! Why the watcher ended goes to the server's event log, whatever ends it short of SIGKILL. The
//! long poll runs on a thread of its own, so that a signal ends the watcher at once and not after
//! the request it holds: the first of the poll's end and a signal decides, and the process exits
//! with the poll still running.

mod directory;
mod protocol;
mod reply;

use std::fs;
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe};
use std::process::ExitCode;
use std::sync::mpsc::{self, Sender};
use std::thread;

use board_core::id::is_valid_id;
use serde_json::json;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

use self::directory::WatcherDir;
use self::protocol::GaveUp;
use self::reply::Ending;
use crate::client::Client;
use crate::commands::{Failure, current_session};
use crate::context::Context;

const USAGE: &str = "usage: session-board watch <session-id>";
const UUID_SOURCE: &str = "/proc/sys/kernel/random/uuid";
const SIGNALS: [(i32, &str); 3] = [(SIGHUP, "HUP"), (SIGINT, "INT"), (SIGTERM, "TERM")];
/// The exit status of a process that panicked.
const PANIC_STATUS: u8 = 101;

/// Watches session `sid` until the user hands something back, requests a deployment, nothing is
/// left to watch, a newer watcher takes over, or a signal ends it.
///
/// # Errors
///
/// Fails with a usage message when the session id is not valid, when the watcher cannot set up,
/// and when a request fails for good.
pub fn run(ctx: &Context, sid: Option<String>) -> Result<ExitCode, Failure> {
    let Some(sid) = sid.filter(|sid| is_valid_id(sid)) else {
        return Err(Failure::new(USAGE));
    };
    current_session::keep_alive(ctx, &sid);
    let watcher = new_watcher_id()?;
    let dir = WatcherDir::create(&ctx.endpoint.state_dir, &watcher)
        .map_err(|error| Failure::new(error.to_string()))?;
    let outcome = watch(ctx, &sid, &watcher, &dir);
    finish(ctx, &sid, &watcher, dir, outcome)
}

/// How the watcher ended.
enum Outcome {
    Ended(Ending),
    GaveUp(GaveUp),
    Signalled(i32),
    /// The watcher failed in a way it has no end of its own for, with the exit status that
    /// failure calls for and what it says, if anything.
    Broke {
        status: u8,
        message: Option<String>,
    },
}

impl Outcome {
    /// The reason and detail the server records.
    fn report(&self) -> (&'static str, String) {
        match self {
            Self::Ended(ending) => (ending.reason.as_str(), ending.detail.clone()),
            Self::GaveUp(gave_up) => ("error", gave_up.to_string()),
            Self::Signalled(signal) => ("signal", signal_name(*signal).to_owned()),
            Self::Broke { status, .. } => ("error", format!("exited with status {status}")),
        }
    }

    fn into_exit(self) -> Result<ExitCode, Failure> {
        match self {
            Self::Ended(_) => Ok(ExitCode::SUCCESS),
            Self::GaveUp(gave_up) => Err(Failure::new(gave_up.to_string())),
            Self::Signalled(signal) => Ok(ExitCode::from(
                u8::try_from(128 + signal).unwrap_or(u8::MAX),
            )),
            Self::Broke {
                status,
                message: Some(message),
            } => Err(Failure::with_code(message, status)),
            Self::Broke {
                status,
                message: None,
            } => Err(Failure::silent(status)),
        }
    }
}

/// The trimmed text of the kernel's random UUID source.
fn new_watcher_id() -> Result<String, Failure> {
    fs::read_to_string(UUID_SOURCE)
        .map(|uuid| uuid.trim_end_matches('\n').to_owned())
        .map_err(|error| Failure::new(format!("cannot read {UUID_SOURCE}: {error}")))
}

/// Runs the long poll until it ends or a signal comes, whichever is first.
fn watch(ctx: &Context, sid: &str, watcher: &str, dir: &WatcherDir) -> Outcome {
    let (sender, outcomes) = mpsc::channel();
    // Signals stay caught for the life of the process: one that comes while the watcher reports
    // its end is ignored.
    let signals = match Signals::new(SIGNALS.map(|(signal, _)| signal)) {
        Ok(signals) => signals,
        Err(error) => {
            return Outcome::Broke {
                status: 1,
                message: Some(format!("cannot handle signals: {error}")),
            };
        }
    };
    forward_signals(signals, sender.clone());
    let (ctx, sid, watcher, dir) = (ctx.clone(), sid.to_owned(), watcher.to_owned(), dir.clone());
    thread::spawn(move || {
        let polled = panic::catch_unwind(AssertUnwindSafe(|| {
            protocol::watch(&Client::new(&ctx), &sid, &watcher, &dir)
        }));
        let outcome = match polled {
            Ok(Ok(ending)) => Outcome::Ended(ending),
            Ok(Err(gave_up)) => Outcome::GaveUp(gave_up),
            Err(_) => Outcome::Broke {
                status: PANIC_STATUS,
                message: None,
            },
        };
        let _ = sender.send(outcome);
    });
    // The signal thread holds a sender for as long as the process runs.
    outcomes.recv().unwrap_or(Outcome::Broke {
        status: 1,
        message: None,
    })
}

fn forward_signals(mut signals: Signals, sender: Sender<Outcome>) {
    thread::spawn(move || {
        for signal in signals.forever() {
            let _ = sender.send(Outcome::Signalled(signal));
        }
    });
}

/// Prints what the watcher has to say, removes its directory and reports its end to the server.
fn finish(
    ctx: &Context,
    sid: &str,
    watcher: &str,
    dir: WatcherDir,
    outcome: Outcome,
) -> Result<ExitCode, Failure> {
    if let Outcome::Ended(ending) = &outcome {
        let mut stdout = io::stdout().lock();
        for line in &ending.lines {
            let _ = writeln!(stdout, "{line}");
        }
        let _ = stdout.flush();
    }
    dir.remove();
    let (reason, detail) = outcome.report();
    let body = json!({"reason": reason, "detail": detail}).to_string();
    let _ = Client::new(ctx).request(
        "POST",
        &format!("sessions/{sid}/watchers/{watcher}/ended"),
        Some(&body),
    );
    outcome.into_exit()
}

fn signal_name(signal: i32) -> &'static str {
    SIGNALS
        .iter()
        .find(|&&(number, _)| number == signal)
        .map_or("", |&(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_is_reported_by_its_short_name_and_exits_with_128_plus_its_number() {
        for (signal, name, status) in [
            (SIGHUP, "HUP", 129),
            (SIGINT, "INT", 130),
            (SIGTERM, "TERM", 143),
        ] {
            let outcome = Outcome::Signalled(signal);
            assert_eq!(outcome.report(), ("signal", name.to_owned()));
            assert_eq!(
                outcome.into_exit().expect("an exit status"),
                ExitCode::from(status)
            );
        }
    }

    #[test]
    fn a_failure_without_an_end_of_its_own_reports_its_exit_status() {
        let outcome = Outcome::Broke {
            status: 101,
            message: None,
        };

        assert_eq!(
            outcome.report(),
            ("error", "exited with status 101".to_owned())
        );
        let failure = outcome.into_exit().expect_err("a failure");
        assert_eq!((failure.message(), failure.code()), (None, 101));
    }

    #[test]
    fn giving_up_reports_and_prints_the_failure() {
        let outcome = Outcome::GaveUp(protocol::GaveUp("broken (tried 7 times)".to_owned()));

        assert_eq!(
            outcome.report(),
            ("error", "broken (tried 7 times)".to_owned())
        );
        let failure = outcome.into_exit().expect_err("a failure");
        assert_eq!(
            (failure.message(), failure.code()),
            (Some("broken (tried 7 times)"), 1)
        );
    }

    #[test]
    fn the_watcher_id_is_a_fresh_uuid() {
        let first = new_watcher_id().expect("a uuid");
        let second = new_watcher_id().expect("a uuid");

        assert_eq!(first.len(), 36);
        assert!(is_valid_id(&first));
        assert_ne!(first, second);
    }
}
