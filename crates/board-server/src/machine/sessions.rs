//! The CPU and memory of each running session, from one sample to the next.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use board_core::board::Link;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SocketDirectory;
use thiserror::Error;
use tokio::sync::Notify;

use super::control_group::{self, GroupUse};
use super::identities::{Identities, SessionIdentity, Standing};
use super::members::members;
use super::other::SessionUse;
use super::processes::{self, Process, ProcessKey};
use super::reading::{CpuCounters, ReadFailure, log_change};
use super::session_cpu::{SessionCpuSample, Walk};
use super::{MachineSettings, container_record, session_memory};
use crate::error::Error;
use crate::state::{AppState, Locked};

/// How long the program of a session in a cage can take to leave the record of its container.
const RECORD_AWAITED_SECONDS: u64 = 60;

/// What a session uses, or why that is not known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum SessionFigures {
    /// There is no earlier sample of it to tell its CPU use from yet.
    Measuring,
    CannotBeRead,
    Ok(SessionUse),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SessionLine {
    pub sid: String,
    pub figures: SessionFigures,
}

/// A live session as its board tells it.
struct Listed {
    sid: String,
    link: Option<Link>,
    /// The number of the last change of its board.
    seq: i64,
}

/// Why the live sessions are not known. Its cause can name a path, so it is not told.
#[derive(Debug, Clone, Copy, PartialEq, Error)]
#[error("the boards cannot be read")]
struct NotListed;

/// What is known of the live sessions. It is in memory only.
#[derive(Default)]
pub(super) struct Sessions {
    identities: Identities,
    /// Told of each listing, after which there can be session hosts to ask.
    listed: Notify,
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    listing: Vec<Listed>,
    findings: Findings,
    listing_failure: Option<NotListed>,
    processes_failure: Option<ReadFailure>,
}

/// What the last samples found.
#[derive(Default)]
struct Findings {
    by_session_host: HashMap<ProcessKey, Found>,
    /// How many samples go by before the memory of all processes is read again.
    samples_until_memory: u32,
}

/// What the last samples found of one session host's session.
#[derive(Default)]
struct Found {
    /// Taken together with the machine's counters of the last sample.
    cpu: Option<SessionCpuSample>,
    /// The memory of its processes outside its container.
    processes_memory: Option<u64>,
    container: Container,
}

/// The container of a session in a cage.
#[derive(Default)]
struct Container {
    /// The directory of its control group, once known.
    group: Option<PathBuf>,
    failure: Option<ReadFailure>,
}

/// What is the same for all sessions of one sample.
struct Moment<'a> {
    settings: &'a MachineSettings,
    /// The uptime in ticks.
    mark: u64,
    walk: Arc<Walk>,
    /// The ticks of all cores since the earlier sample, `None` without one.
    capacity: Option<u64>,
    ticks_per_second: u64,
}

impl Sessions {
    /// Takes the live sessions from their boards. When that fails, the ones known before stay.
    pub async fn list(&self, app: &Arc<AppState>) {
        let listing = app.with_lock(live_sessions).await;
        let mut kept = self.lock();
        log_change(
            &mut kept.listing_failure,
            listing.is_err().then_some(NotListed),
            &"the list of the running sessions",
        );
        if let Ok(listing) = listing {
            kept.listing = listing;
        }
        self.identities.follow(
            kept.listing
                .iter()
                .filter_map(|session| Some((session.sid.as_str(), session.link.as_ref()?))),
        );
        self.listed.notify_one();
    }

    /// Asks the session hosts that are due after each listing. It never ends.
    pub async fn confirm_listed(&self, sockets: Option<&SocketDirectory>, proc_directory: &Path) {
        loop {
            self.listed.notified().await;
            self.identities.confirm(sockets, proc_directory).await;
        }
    }

    /// One line for each listed session, in their order. `earlier` and `now` are the machine's
    /// counters of the sample before and of this one; without `earlier`, nothing is told from
    /// what was found before. It blocks.
    pub fn sample(
        &self,
        settings: &MachineSettings,
        earlier: Option<CpuCounters>,
        now: Option<CpuCounters>,
    ) -> Result<Vec<SessionLine>, ReadFailure> {
        let mut kept = self.lock();
        let Kept {
            listing,
            findings,
            processes_failure,
            ..
        } = &mut *kept;
        if earlier.is_none() {
            findings.drop_figures();
        }
        let mut standings = self.standings(listing);
        let is_any_confirmed = standings
            .iter()
            .any(|standing| matches!(standing, Standing::Confirmed(_)));
        if !is_any_confirmed {
            findings.by_session_host.clear();
            return Ok(lines(listing, &standings, &HashMap::new()));
        }

        let ticks_per_second = rustix::param::clock_ticks_per_second();
        let walked = processes::uptime(&settings.proc_directory, ticks_per_second)
            .and_then(|mark| Ok((mark, processes::walk(&settings.proc_directory)?)));
        log_change(
            processes_failure,
            walked.as_ref().err().copied(),
            &"the processes of the machine",
        );
        // The next sample is compared with the machine's counters of this one, so nothing found
        // before this one may stay.
        let (mark, table) = walked.inspect_err(|_| findings.drop_figures())?;
        self.identities.drop_ended(&table);
        for standing in &mut standings {
            if let Standing::Confirmed(identity) = *standing
                && table.find(identity.session_host).is_none()
            {
                *standing = Standing::NotConfirmed;
            }
        }

        let shown = shown(listing, &standings);
        let session_hosts: Vec<ProcessKey> = shown.keys().copied().collect();
        let mut members = members(&table, &session_hosts);
        findings
            .by_session_host
            .retain(|session_host, _| shown.contains_key(session_host));
        findings.read_memory(&settings.proc_directory, &members);

        let moment = Moment {
            settings,
            mark,
            walk: Arc::new(Walk::new(table, &members)),
            capacity: earlier
                .zip(now)
                .and_then(|(earlier, now)| now.capacity_since(earlier)),
            ticks_per_second,
        };
        let figures: HashMap<&str, SessionFigures> = shown
            .into_iter()
            .map(|(session_host, (sid, identity))| {
                let processes = members.remove(&session_host).unwrap_or_default();
                let found = findings.by_session_host.entry(session_host).or_default();
                (sid, found.figures(sid, identity, processes, &moment))
            })
            .collect();
        Ok(lines(listing, &standings, &figures))
    }

    fn standings(&self, listing: &[Listed]) -> Vec<Standing> {
        listing
            .iter()
            .map(|session| match session.link {
                Some(_) => self.identities.standing(&session.sid),
                None => Standing::NotConfirmed,
            })
            .collect()
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        // What a panicked holder left is replaced or dropped by the next sample.
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Findings {
    /// Drops what only holds beside the sample before. The known containers stay.
    fn drop_figures(&mut self) {
        for found in self.by_session_host.values_mut() {
            found.cpu = None;
            found.processes_memory = None;
        }
        self.samples_until_memory = 0;
    }

    /// Reads the memory of the `members` of each session host if its turn has come, and
    /// otherwise of those alone that have no figure yet.
    fn read_memory(&mut self, proc_directory: &Path, members: &HashMap<ProcessKey, Vec<Process>>) {
        let is_due = self.samples_until_memory == 0;
        let begun = Instant::now();
        for (session_host, members) in members {
            let found = self.by_session_host.entry(*session_host).or_default();
            if is_due || found.processes_memory.is_none() {
                let memory = session_memory::of_members(proc_directory, members);
                found.processes_memory = Some(memory);
            }
        }
        if is_due {
            self.samples_until_memory = session_memory::samples_between_readings(begun.elapsed());
        }
        self.samples_until_memory -= 1;
    }
}

impl Found {
    /// What the session `sid` uses, whose members outside a container are `processes`.
    fn figures(
        &mut self,
        sid: &str,
        identity: SessionIdentity,
        processes: Vec<Process>,
        moment: &Moment<'_>,
    ) -> SessionFigures {
        let container = match identity.location {
            SessionLocation::Host => None,
            SessionLocation::Cage => match self.container.read(sid, identity.program, moment) {
                Ok(used) => Some(used),
                Err(figures) => {
                    self.cpu = None;
                    return figures;
                }
            },
        };
        let sample = SessionCpuSample::new(
            moment.mark,
            Arc::clone(&moment.walk),
            processes,
            container.map(|container| container.cpu_usec),
        );
        let cpu_percent = self
            .cpu
            .as_ref()
            .zip(moment.capacity)
            .and_then(|(earlier, capacity)| {
                sample.percent_since(earlier, capacity, moment.ticks_per_second)
            });
        self.cpu = Some(sample);
        match (cpu_percent, self.processes_memory) {
            (Some(cpu_percent), Some(memory_bytes)) => SessionFigures::Ok(SessionUse {
                cpu_percent,
                memory_bytes: container.map_or(memory_bytes, |container| {
                    memory_bytes.saturating_add(container.memory_bytes)
                }),
            }),
            _ => SessionFigures::Measuring,
        }
    }
}

impl Container {
    /// What the container that `program` started uses, or what to tell of the session `sid`
    /// without that.
    fn read(
        &mut self,
        sid: &str,
        program: ProcessKey,
        moment: &Moment<'_>,
    ) -> Result<GroupUse, SessionFigures> {
        let settings = moment.settings;
        let Some(runtime_directory) = &settings.runtime_directory else {
            return Err(SessionFigures::CannotBeRead);
        };
        if self.group.is_none() {
            self.group = container_record::control_group(
                program,
                runtime_directory,
                &settings.control_groups,
                settings.user,
            );
        }
        let Some(group) = &self.group else {
            return Err(moment.without_container(program));
        };
        let used = control_group::read(group);
        if used.is_err() && !group.is_dir() {
            self.group = None;
            return Err(moment.without_container(program));
        }
        log_change(
            &mut self.failure,
            used.err(),
            &format_args!("the container of session {sid}"),
        );
        used.map_err(|_| SessionFigures::CannotBeRead)
    }
}

impl Moment<'_> {
    /// What to tell of a session in a cage whose container is not known: the record of a
    /// `program` that has just started can still come.
    fn without_container(&self, program: ProcessKey) -> SessionFigures {
        let age = self.mark.saturating_sub(program.started);
        if age < RECORD_AWAITED_SECONDS.saturating_mul(self.ticks_per_second) {
            SessionFigures::Measuring
        } else {
            SessionFigures::CannotBeRead
        }
    }
}

/// The live sessions in the order of their boards. Only this runs under the board lock.
fn live_sessions(locked: &mut Locked<'_>) -> Result<Vec<Listed>, Error> {
    let mut sessions = Vec::new();
    for (sid, board) in locked.all_boards()? {
        if !locked.store().is_live(&sid).unwrap_or(true) {
            continue;
        }
        // A session whose board is unreadable runs all the same.
        let (link, seq) = board.map_or((None, 0), |board| (board.link(), board.seq()));
        sessions.push(Listed { sid, link, seq });
    }
    Ok(sessions)
}

/// The confirmed session that each session host's usage is told of. Two sessions can have one
/// session host, when its program went on to another session; the one whose board changed last
/// has it.
fn shown<'a>(
    listing: &'a [Listed],
    standings: &[Standing],
) -> HashMap<ProcessKey, (&'a str, SessionIdentity)> {
    let mut confirmed: Vec<_> = listing
        .iter()
        .zip(standings)
        .filter_map(|(session, standing)| match standing {
            Standing::Confirmed(identity) => Some((session, *identity)),
            Standing::Awaited | Standing::NotConfirmed => None,
        })
        .collect();
    confirmed.sort_by_key(|(session, _)| session.seq);
    // A later one takes the place of an earlier one.
    confirmed
        .into_iter()
        .map(|(session, identity)| (identity.session_host, (session.sid.as_str(), identity)))
        .collect()
}

/// The line of each listed session, with its `figures` by session id.
fn lines(
    listing: &[Listed],
    standings: &[Standing],
    figures: &HashMap<&str, SessionFigures>,
) -> Vec<SessionLine> {
    listing
        .iter()
        .zip(standings)
        .map(|(session, standing)| SessionLine {
            sid: session.sid.clone(),
            figures: match standing {
                Standing::Awaited => SessionFigures::Measuring,
                Standing::NotConfirmed => SessionFigures::CannotBeRead,
                Standing::Confirmed(_) => figures
                    .get(session.sid.as_str())
                    .copied()
                    .unwrap_or(SessionFigures::CannotBeRead),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests;
