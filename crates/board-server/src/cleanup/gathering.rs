//! Finding what is in use, without leaving a trace on disk.

use std::collections::{BTreeMap, BTreeSet};

use board_core::id::is_valid_id;
use board_core::lifeline;
use board_core::state_directory::LIFELINES;
use board_session_host::presence;
use board_session_host::socket_dir::SessionName;

use super::containment::Directories;
use super::selection::{Present, SessionHosts};

/// Asks which session hosts are there. This may wait for one that does not answer, so it comes
/// before a lock is taken, and [`gather`] after.
pub async fn ask_session_hosts(directories: &Directories) -> SessionHosts {
    let Some(runtime) = directories.runtime() else {
        return SessionHosts::There(BTreeSet::new());
    };
    match presence::session_hosts(runtime).await {
        Ok(names) => SessionHosts::There(names.into_iter().collect()),
        Err(error) => SessionHosts::CannotTell(error.to_string()),
    }
}

/// Probes every lifeline and every claim on a session host's name, without waiting for anything.
/// What `asked` found stays found, whatever the claims say by now. `starting` holds the names of the
/// starts the server remembers.
#[must_use]
pub fn gather(
    directories: &Directories,
    asked: SessionHosts,
    starting: BTreeSet<SessionName>,
) -> Present {
    let mut live = BTreeSet::new();
    let mut unprobed = BTreeMap::new();
    let store = directories.store();
    let lifelines = directories.subdirectory(LIFELINES);
    // Lifelines that cannot be listed are the selection's to judge.
    let sids = lifelines
        .entries()
        .into_iter()
        .flatten()
        .map(|(sid, _)| sid);
    for sid in sids.filter(|sid| is_valid_id(sid)) {
        match lifeline::is_live(&store.lifeline_file(sid)) {
            Ok(true) => {
                live.insert(sid.clone());
            }
            Ok(false) => {}
            Err(error) => {
                unprobed.insert(sid.clone(), error.to_string());
            }
        }
    }
    Present {
        live,
        unprobed,
        session_hosts: with_claimed_names(directories, asked),
        starting,
    }
}

fn with_claimed_names(directories: &Directories, asked: SessionHosts) -> SessionHosts {
    match (asked, directories.runtime()) {
        (SessionHosts::There(mut names), Some(runtime)) => {
            match presence::claimed_names(runtime, |_| true) {
                Ok(claimed) => {
                    names.extend(claimed);
                    SessionHosts::There(names)
                }
                Err(error) => SessionHosts::CannotTell(error.to_string()),
            }
        }
        (asked, _) => asked,
    }
}

#[cfg(test)]
mod tests;
