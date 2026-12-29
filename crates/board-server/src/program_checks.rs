//! Which of the programs the board knows still run, each asked for once in a while and beside the
//! answers that tell it, as a session host may take long to answer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use board_session_host::socket_dir::SocketDirectory;

use crate::resumed_starts::KnownProgram;
use crate::session_hosts;

/// How long what a session host answered is gone by before it is asked again.
const KEPT_FOR: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy)]
struct Answer {
    at: Instant,
    runs: bool,
}

#[derive(Debug, Default)]
struct Check {
    /// The last answer; `None` until there is one.
    answer: Option<Answer>,
    is_refreshing: bool,
}

impl Check {
    fn is_due(&self, now: Instant) -> bool {
        !self.is_refreshing
            && self
                .answer
                .is_none_or(|answer| now.saturating_duration_since(answer.at) >= KEPT_FOR)
    }
}

/// The last answer for each program asked about. Its lock is not held while a session host is
/// asked.
#[derive(Debug, Default)]
pub(crate) struct ProgramChecks(Mutex<HashMap<KnownProgram, Check>>);

/// What is known of some programs right now.
#[derive(Debug)]
pub(crate) struct Known {
    /// Those that run, and those that have not answered yet.
    pub running: HashSet<KnownProgram>,
    /// What is to be asked anew, beside the answer that uses `running`.
    pub due: Vec<Refresh>,
}

impl ProgramChecks {
    fn checks(&self) -> MutexGuard<'_, HashMap<KnownProgram, Check>> {
        // Every change to the map leaves it whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is known of `programs`, all that are asked about at `now`; the others are dropped. An
    /// answer is used however old it is, until the one that replaces it is there.
    pub fn known(self: &Arc<Self>, programs: HashSet<KnownProgram>, now: Instant) -> Known {
        let mut checks = self.checks();
        // One being refreshed stays, so that it is not asked twice at a time.
        checks.retain(|program, check| check.is_refreshing || programs.contains(program));
        let mut known = Known {
            running: HashSet::new(),
            due: Vec::new(),
        };
        for program in programs {
            let check = checks.entry(program.clone()).or_default();
            if check.is_due(now) {
                check.is_refreshing = true;
                known.due.push(Refresh {
                    checks: Arc::clone(self),
                    program: program.clone(),
                });
            }
            if check.answer.is_none_or(|answer| answer.runs) {
                known.running.insert(program);
            }
        }
        known
    }
}

/// One program that is being asked for. It can be asked for again once this is dropped.
#[derive(Debug)]
pub(crate) struct Refresh {
    checks: Arc<ProgramChecks>,
    program: KnownProgram,
}

impl Refresh {
    /// Asks the program's session host in `directory` and keeps the answer.
    pub async fn ask(self, directory: &SocketDirectory) {
        let runs = session_hosts::runs(directory, &self.program).await;
        self.keep(runs, Instant::now());
    }

    fn keep(self, runs: bool, at: Instant) {
        if let Some(check) = self.checks.checks().get_mut(&self.program) {
            check.answer = Some(Answer { at, runs });
        }
    }
}

impl Drop for Refresh {
    fn drop(&mut self) {
        if let Some(check) = self.checks.checks().get_mut(&self.program) {
            check.is_refreshing = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(program_pid: u32) -> KnownProgram {
        KnownProgram::Linked {
            name: "api".parse().unwrap(),
            program_pid,
        }
    }

    /// Whether `program` counts as running, and what is due.
    fn ask(
        checks: &Arc<ProgramChecks>,
        program: &KnownProgram,
        now: Instant,
    ) -> (bool, Vec<Refresh>) {
        let known = checks.known(HashSet::from([program.clone()]), now);
        (known.running.contains(program), known.due)
    }

    fn only(mut due: Vec<Refresh>) -> Refresh {
        assert_eq!(due.len(), 1, "{due:?}");
        due.remove(0)
    }

    #[test]
    fn an_answer_is_kept_for_ten_seconds_and_used_until_the_next_one_is_there() {
        let checks = Arc::<ProgramChecks>::default();
        let api = program(200);
        let first = Instant::now();

        let (runs, due) = ask(&checks, &api, first);
        assert!(runs, "it has not answered yet");
        only(due).keep(false, first);

        let almost = first + KEPT_FOR.saturating_sub(Duration::from_millis(1));
        let (runs, due) = ask(&checks, &api, almost);
        assert!(!runs);
        assert!(due.is_empty(), "{due:?}");

        let (runs, due) = ask(&checks, &api, first + KEPT_FOR);
        assert!(!runs, "the last answer is used");
        let refresh = only(due);
        let (runs, due) = ask(&checks, &api, first + KEPT_FOR * 3);
        assert!(!runs);
        assert!(due.is_empty(), "it is being asked: {due:?}");

        refresh.keep(true, first + KEPT_FOR * 3);
        let (runs, due) = ask(&checks, &api, first + KEPT_FOR * 3);
        assert!(runs);
        assert!(due.is_empty(), "{due:?}");
    }

    #[test]
    fn a_refresh_that_came_to_nothing_is_made_again() {
        let checks = Arc::<ProgramChecks>::default();
        let api = program(200);
        let now = Instant::now();

        drop(only(ask(&checks, &api, now).1));

        let (runs, due) = ask(&checks, &api, now);
        assert!(runs);
        only(due);
    }

    #[test]
    fn what_nobody_asks_about_is_dropped() {
        let checks = Arc::<ProgramChecks>::default();
        let (api, other) = (program(200), program(300));
        let now = Instant::now();
        only(ask(&checks, &api, now).1).keep(false, now);

        let (runs, due) = ask(&checks, &other, now);
        assert!(runs, "another program of the same name");
        assert!(!checks.checks().contains_key(&api));

        checks.known(HashSet::new(), now);
        assert!(checks.checks().contains_key(&other), "it is being asked");
        only(due).keep(true, now);
        checks.known(HashSet::new(), now);
        assert!(checks.checks().is_empty());
    }
}
