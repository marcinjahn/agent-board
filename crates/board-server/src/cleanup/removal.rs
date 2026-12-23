//! Removing what was selected, each entry looked at again right before it goes.

use std::collections::BTreeSet;
use std::io;

use board_core::lifeline::ForRemoval;
use board_session_host::presence;
use board_session_host::socket_dir::{HostFile, SessionName};
use serde::{Deserialize, Serialize};

use super::containment::{Directories, Look, Place};
use super::entry::{Entry, Kind, Target};
use super::selection::Selection;

/// What became of the entries that were to go.
#[derive(Debug, Default)]
pub struct Outcome {
    /// The entries that are gone, with the size of what was still there to remove.
    pub removed: Vec<Entry>,
    pub kept: Vec<Kept>,
    pub failed: Vec<Failed>,
}

impl Outcome {
    /// The size of everything removed.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.removed.iter().map(Entry::bytes).sum()
    }
}

/// An entry that no longer was to go when it was looked at again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub id: String,
    pub reason: String,
}

/// An entry that could not be removed, or not all of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    pub id: String,
    pub error: String,
}

/// Removes the entries of `selection` whose ids are in `ids`; any other id is not found and does
/// nothing. One that fails does not stop the rest.
///
/// `is_starting` tells whether the server remembers a start under a name by now. `session_removed`
/// is given the id of each session once its board is gone, also when its lifeline file then cannot
/// be removed.
pub fn remove(
    directories: &Directories,
    selection: &Selection,
    ids: &BTreeSet<String>,
    is_starting: impl Fn(&SessionName) -> bool,
    session_removed: impl FnMut(&str),
) -> Outcome {
    let mut removal = Removal {
        directories,
        is_starting,
        session_removed,
        linked: BTreeSet::new(),
    };
    let mut outcome = Outcome::default();
    // The sessions come first, so what stays of them is known when it comes to the session hosts.
    for entry in selection.entries() {
        let id = entry.id();
        let result = ids.contains(&id).then(|| removal.remove(entry));
        if let Target::Session {
            link: Some(name), ..
        } = &entry.target
            && !matches!(result, Some(Ok(_)))
        {
            removal.linked.insert(name.clone());
        }
        match result {
            None => {}
            Some(Ok(target)) => outcome.removed.push(Entry {
                target,
                ..entry.clone()
            }),
            Some(Err(Stays::Kept(reason))) => outcome.kept.push(Kept { id, reason }),
            Some(Err(Stays::Failed(error))) => outcome.failed.push(Failed {
                id,
                error: error.to_string(),
            }),
        }
    }
    outcome
}

/// Why an entry is still there.
enum Stays {
    Kept(String),
    Failed(io::Error),
}

impl Stays {
    fn kept(reason: impl Into<String>) -> Self {
        Self::Kept(reason.into())
    }

    fn already_gone() -> Self {
        Self::kept("already gone")
    }

    fn changed() -> Self {
        Self::kept("it has changed meanwhile")
    }

    fn live() -> Self {
        Self::kept("its lifeline is held")
    }
}

impl From<io::Error> for Stays {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

struct Removal<'a, IsStarting, SessionRemoved> {
    directories: &'a Directories,
    is_starting: IsStarting,
    session_removed: SessionRemoved,
    /// The session hosts that sessions of the selection which stay are linked to.
    linked: BTreeSet<SessionName>,
}

impl<IsStarting, SessionRemoved> Removal<'_, IsStarting, SessionRemoved>
where
    IsStarting: Fn(&SessionName) -> bool,
    SessionRemoved: FnMut(&str),
{
    /// Removes the entry and returns what of it was still there.
    fn remove(&mut self, entry: &Entry) -> Result<Target, Stays> {
        match &entry.target {
            Target::Session {
                link,
                owned,
                board,
                lifeline,
            } => self.remove_session(&entry.name, link.as_ref(), owned, board, lifeline),
            Target::Leftover(place) if entry.kind == Kind::LIFELINE => {
                remove_leftover_lifeline(place)
            }
            Target::Leftover(place) if entry.kind == Kind::IMAGES => {
                let host = entry.name.parse().map_err(io::Error::other)?;
                self.check_nothing_runs_as(&host)?;
                remove_leftover(place)
            }
            Target::Leftover(place) => remove_leftover(place),
            Target::HostFiles { host, files } => self.remove_host_files(host, files),
        }
    }

    /// The board goes last but for the lifeline, so that a removal that is interrupted leaves a
    /// session that is selected again. The lifeline's lock keeps the session from coming alive
    /// until then.
    fn remove_session(
        &mut self,
        sid: &str,
        link: Option<&SessionName>,
        owned: &[Place],
        board: &Place,
        lifeline: &Place,
    ) -> Result<Target, Stays> {
        let guard = match lifeline.take_lifeline()? {
            ForRemoval::Held => return Err(Stays::live()),
            ForRemoval::Missing => None,
            ForRemoval::Taken(guard) => Some(guard),
        };
        if let Some(name) = link {
            self.check_nothing_runs_as(name)?;
        }
        let board = unchanged(board)?;
        let owned = owned.iter().map(unchanged).collect::<Result<Vec<_>, _>>()?;
        let lifeline = unchanged(lifeline)?;
        if !owned
            .iter()
            .chain([&board, &lifeline])
            .any(Place::holds_something)
        {
            return Err(Stays::already_gone());
        }

        for place in owned.iter().chain([&board]) {
            place.remove()?;
        }
        (self.session_removed)(sid);
        if let Some(guard) = guard {
            lifeline.remove_lifeline(guard)?;
        }
        Ok(Target::Session {
            link: link.cloned(),
            owned,
            board,
            lifeline,
        })
    }

    /// Stops a removal unless the session host `name` is gone and is not being started.
    fn check_nothing_runs_as(&self, name: &SessionName) -> Result<(), Stays> {
        if (self.is_starting)(name) {
            return Err(Stays::kept(format!("session host {name} is starting")));
        }
        let Some(runtime) = self.directories.runtime() else {
            return Err(Stays::kept(format!(
                "whether the session host {name} is there cannot be told without a runtime directory"
            )));
        };
        match presence::claimed_names(runtime, |claimed| claimed == name) {
            Ok(claimed) if claimed.is_empty() => Ok(()),
            Ok(_) => Err(Stays::kept(format!("session host {name} is there"))),
            Err(error) => Err(Stays::kept(format!(
                "whether the session host {name} is there cannot be told: {error}"
            ))),
        }
    }

    fn remove_host_files(
        &self,
        host: &SessionName,
        selected: &[HostFile],
    ) -> Result<Target, Stays> {
        if (self.is_starting)(host) {
            return Err(Stays::kept("it is starting"));
        }
        if self.linked.contains(host) {
            return Err(Stays::kept("a session that stays is linked to it"));
        }
        let Some(files) = self.directories.remove_host_files(host, selected)? else {
            return Err(Stays::kept("its name is claimed"));
        };
        if files.is_empty() {
            let is_there = self.directories.host_files().contains_key(host);
            return Err(if is_there {
                Stays::changed()
            } else {
                Stays::already_gone()
            });
        }
        Ok(Target::HostFiles {
            host: host.clone(),
            files,
        })
    }
}

/// The place with what is still there, unless that is no longer what was selected.
fn unchanged(place: &Place) -> Result<Place, Stays> {
    match place.look_again()? {
        Look::Unchanged => Ok(place.clone()),
        Look::Gone => Ok(place.clone().emptied()),
        Look::Changed => Err(Stays::changed()),
    }
}

fn still_there(place: &Place) -> Result<Place, Stays> {
    let place = unchanged(place)?;
    if place.holds_something() {
        Ok(place)
    } else {
        Err(Stays::already_gone())
    }
}

fn remove_leftover(place: &Place) -> Result<Target, Stays> {
    let place = still_there(place)?;
    place.remove()?;
    Ok(Target::Leftover(place))
}

fn remove_leftover_lifeline(place: &Place) -> Result<Target, Stays> {
    let guard = match place.take_lifeline()? {
        ForRemoval::Held => return Err(Stays::live()),
        ForRemoval::Missing => return Err(Stays::already_gone()),
        ForRemoval::Taken(guard) => guard,
    };
    let place = still_there(place)?;
    place.remove_lifeline(guard)?;
    Ok(Target::Leftover(place))
}

#[cfg(test)]
mod tests;
