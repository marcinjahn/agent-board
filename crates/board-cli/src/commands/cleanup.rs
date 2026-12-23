//! The `cleanup` command: lists what the board keeps for sessions that are gone, and removes it
//! once that is agreed to.

mod age;
mod cleaner;
mod layout;
mod output;

use std::collections::BTreeSet;
use std::env;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use board_core::config::control_socket_directory;
use board_server::cleanup::{Kept, RemovalReport};
use jiff::tz::TimeZone;

pub use age::{Age, InvalidAge};
use cleaner::{Cleaner, Purpose};

use crate::commands::{Failure, refuse_in_cage};
use crate::context::Context;
use crate::skill_backup::{self, Backup};

/// What `cleanup` was asked for on its command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arguments {
    pub older_than: Age,
    pub dry_run: bool,
    pub yes: bool,
}

/// What the command needs to know about where it runs.
struct Environment {
    board: Context,
    home: Option<PathBuf>,
    control_sockets: Option<PathBuf>,
}

impl Environment {
    fn from_env() -> Result<Self, Failure> {
        Ok(Self {
            board: Context::from_env().map_err(|error| Failure::new(error.to_string()))?,
            home: env::var_os("HOME")
                .filter(|home| !home.is_empty())
                .map(PathBuf::from),
            control_sockets: control_socket_directory(|name| env::var_os(name)),
        })
    }
}

/// Lists what can go, asks, and removes what was listed.
///
/// # Errors
///
/// Fails inside a cage, when what can go cannot be found out, when it cannot ask because there is
/// no terminal, and when something could not be removed.
pub fn run(arguments: Arguments) -> Result<ExitCode, Failure> {
    refuse_in_cage(
        "cleanup",
        "a cage cannot tell which of the host's sessions are running",
    )?;
    let environment = Environment::from_env()?;
    let backups = environment
        .home
        .as_ref()
        .map_or_default(|home| skill_backup::find(&home.join(".claude")));
    let purpose = if arguments.dry_run {
        Purpose::Look
    } else {
        Purpose::Remove
    };
    let mut cleaner = cleaner::open(&environment, arguments.older_than.duration(), purpose)?;
    clean_up(cleaner.as_mut(), arguments, &backups)
}

fn clean_up(
    cleaner: &mut dyn Cleaner,
    arguments: Arguments,
    backups: &[Backup],
) -> Result<ExitCode, Failure> {
    let zone = TimeZone::system();
    let listing = cleaner.list()?;
    print(&output::listing(&listing, backups, &zone))
        .map_err(|error| Failure::new(format!("cleanup: cannot write the listing: {error}")))?;
    if arguments.dry_run || listing.entries.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }

    if !arguments.yes {
        if !io::stdin().is_terminal() {
            return Err(Failure::new(
                "cleanup: nothing was removed: without a terminal it cannot ask; use --yes to \
                 remove what is listed",
            ));
        }
        if cleaner.keeps_the_server_from_starting() {
            say("The board server cannot start until this is answered.");
        }
        if !agreed() {
            // The listing is out and nothing changed, so a closed pipe is no failure.
            let _ = print("Nothing was removed.\n");
            return Ok(ExitCode::SUCCESS);
        }
    }

    let ids: Vec<String> = listing.entries.into_iter().map(|entry| entry.id).collect();
    let mut report = cleaner.remove(&ids)?;
    keep_the_unanswered(&ids, &mut report);
    // The removal is done: what failed must still be said when this cannot be written.
    let _ = print(&output::removal(&report, &zone));
    if report.failed.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    for failed in &report.failed {
        say(&format!(
            "session-board: cleanup: cannot remove {}: {}",
            output::printable(&failed.id),
            output::printable(&failed.error)
        ));
    }
    Err(Failure::silent(1))
}

/// A removal selects again, so an entry that came into use since it was listed is not in the
/// report at all. It was asked for, so it is reported as kept.
fn keep_the_unanswered(asked: &[String], report: &mut RemovalReport) {
    let answered: BTreeSet<&str> = report
        .removed
        .iter()
        .map(|entry| entry.id.as_str())
        .chain(report.kept.iter().map(|kept| kept.id.as_str()))
        .chain(report.failed.iter().map(|failed| failed.id.as_str()))
        .collect();
    let unanswered: Vec<Kept> = asked
        .iter()
        .filter(|id| !answered.contains(id.as_str()))
        .map(|id| Kept {
            id: id.clone(),
            reason: "in use now, or no longer there".to_owned(),
        })
        .collect();
    report.kept.extend(unanswered);
}

/// Asks whether to remove. Only `y` or `yes` agrees; the end of the input does not.
fn agreed() -> bool {
    let mut stderr = io::stderr();
    let _ = write!(stderr, "Remove? [y/N] ");
    let _ = stderr.flush();
    let mut answer = String::new();
    match io::stdin().lock().read_line(&mut answer) {
        Ok(0) | Err(_) => {
            // Nothing was typed that would have ended the line.
            say("");
            false
        }
        Ok(_) => {
            let answer = answer.trim();
            answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
        }
    }
}

fn print(text: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(text.as_bytes())?;
    stdout.flush()
}

/// Writes a line on standard error, which may be a terminal that hung up.
fn say(line: &str) {
    let _ = writeln!(io::stderr(), "{line}");
}

#[cfg(test)]
mod tests {
    use board_server::cleanup::{Failed, ListedEntry};

    use super::*;

    #[test]
    fn an_entry_the_removal_says_nothing_about_is_kept() {
        let mut report = RemovalReport {
            removed: vec![ListedEntry {
                id: "session/a".to_owned(),
                kind: "session".to_owned(),
                name: "a".to_owned(),
                title: None,
                archived: false,
                last_changed: "2026-12-01T10:00:00Z".to_owned(),
                bytes: 1,
            }],
            bytes: 1,
            kept: vec![Kept {
                id: "session/b".to_owned(),
                reason: "its lifeline is held".to_owned(),
            }],
            failed: vec![Failed {
                id: "session/c".to_owned(),
                error: "denied".to_owned(),
            }],
        };
        let asked = ["session/a", "session/b", "session/c", "session/d"].map(str::to_owned);

        keep_the_unanswered(&asked, &mut report);

        assert_eq!(
            report
                .kept
                .iter()
                .map(|kept| (kept.id.as_str(), kept.reason.as_str()))
                .collect::<Vec<_>>(),
            [
                ("session/b", "its lifeline is held"),
                ("session/d", "in use now, or no longer there"),
            ]
        );
    }
}
