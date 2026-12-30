//! The deploy hub the server is starting, or how its last start failed, and which session that
//! start brought.
//!
//! This is not kept across restarts: a start that was under way then is forgotten, and its session
//! is one started by hand for the server that comes after.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use board_session_host::protocol::SessionInfo;

use crate::start::NOT_FINISHED;
use crate::start::id::StartId;
use crate::starting::HostIdentity;

/// The session host a registration came through, as far as a start of a hub is known by it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Told {
    /// The id of the start it says it was started by.
    start: String,
    identity: HostIdentity,
}

impl Told {
    /// `None` for a session host that tells no start or not its own process id.
    pub fn of(info: &SessionInfo) -> Option<Self> {
        Some(Self {
            start: info.resumed_start.clone()?,
            identity: HostIdentity::of(info)?,
        })
    }
}

/// The session host of a start, and its session.
#[derive(Debug)]
enum Host {
    /// The start has not come back, so a session that registers with its id is not checked yet.
    Launching {
        registered: Option<(HostIdentity, String)>,
    },
    Launched {
        identity: HostIdentity,
        sid: Option<String>,
    },
    /// The start did not say which it is, so no session is known to be its own.
    Unknown,
}

#[derive(Debug)]
struct Start {
    attempt: u64,
    id: StartId,
    host: Host,
    /// Why it failed. Its session may come up all the same, and is the hub then.
    failure: Option<String>,
}

#[derive(Debug, Default)]
struct State {
    last_attempt: u64,
    start: Option<Start>,
}

impl State {
    fn is_under_way(&self) -> bool {
        self.start
            .as_ref()
            .is_some_and(|start| start.failure.is_none())
    }

    fn of_attempt(&mut self, attempt: u64) -> Option<&mut Start> {
        self.start
            .as_mut()
            .filter(|start| start.attempt == attempt && start.failure.is_none())
    }
}

/// The start of a hub, behind a lock of its own. It is never held across an await and never takes
/// the board-write lock, so that lock may be held while taking it.
#[derive(Debug, Default)]
pub(crate) struct HubStart(Mutex<State>);

impl HubStart {
    fn state(&self) -> MutexGuard<'_, State> {
        // Every change leaves the state whole, so a request that panicked leaves nothing half-done
        // behind.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Enters the start `id` as under way, in the place of one that failed. `None` when one is
    /// under way already.
    pub fn begin(self: &Arc<Self>, id: StartId) -> Option<Attempt> {
        let mut state = self.state();
        if state.is_under_way() {
            return None;
        }
        state.last_attempt += 1;
        let number = state.last_attempt;
        state.start = Some(Start {
            attempt: number,
            id,
            host: Host::Launching { registered: None },
            failure: None,
        });
        Some(Attempt {
            start: Arc::clone(self),
            number,
        })
    }

    pub fn is_under_way(&self) -> bool {
        self.state().is_under_way()
    }

    /// Why the last start brought no hub.
    pub fn failure(&self) -> Option<String> {
        self.state().start.as_ref()?.failure.clone()
    }

    /// The session that registered with the id of a start that has not come back. Whether it is the
    /// one that was started is known in a moment, so nobody is to be asked about it.
    pub fn unchecked_session(&self) -> Option<String> {
        match &self.state().start.as_ref()?.host {
            Host::Launching { registered } => registered.as_ref().map(|(_, sid)| sid.clone()),
            Host::Launched { .. } | Host::Unknown => None,
        }
    }

    /// Notes that the session `sid` registered through the session host `told`, and returns whether
    /// it is the one that was started: by the id of the start and the identity of its session host.
    pub fn registered(&self, told: &Told, sid: &str) -> bool {
        let mut state = self.state();
        let Some(start) = state
            .start
            .as_mut()
            .filter(|start| start.id.is_told_by(Some(&told.start)))
        else {
            return false;
        };
        match &mut start.host {
            Host::Launching { registered } => {
                *registered = Some((told.identity, sid.to_owned()));
                false
            }
            Host::Launched {
                identity,
                sid: known,
            } if *identity == told.identity => {
                *known = Some(sid.to_owned());
                true
            }
            Host::Launched { .. } | Host::Unknown => false,
        }
    }

    /// Forgets the start, however it stands: there is a hub.
    pub fn forget(&self) {
        self.state().start = None;
    }
}

/// One start of a hub that is under way. It is failed when it is dropped, unless there is a hub by
/// then or it was failed with a reason: whatever ends its task ends its state.
#[derive(Debug)]
pub(crate) struct Attempt {
    start: Arc<HubStart>,
    number: u64,
}

impl Attempt {
    /// Notes which session host was started, and returns its session if that has registered.
    pub fn launched(&self, identity: Option<HostIdentity>) -> Option<String> {
        let mut state = self.start.state();
        let start = state.of_attempt(self.number)?;
        let Some(identity) = identity else {
            start.host = Host::Unknown;
            return None;
        };
        let sid = match &start.host {
            Host::Launching {
                registered: Some((told, sid)),
            } if *told == identity => Some(sid.clone()),
            _ => None,
        };
        start.host = Host::Launched {
            identity,
            sid: sid.clone(),
        };
        sid
    }

    /// Whether this start is still the one under way, so that there is no hub yet.
    pub fn is_under_way(&self) -> bool {
        self.start.state().of_attempt(self.number).is_some()
    }

    pub fn has_registered(&self) -> bool {
        matches!(
            self.start.state().of_attempt(self.number),
            Some(Start {
                host: Host::Launched { sid: Some(_), .. },
                ..
            })
        )
    }

    pub fn fail(self, reason: String) {
        self.end(reason);
    }

    fn end(&self, reason: String) {
        if let Some(start) = self.start.state().of_attempt(self.number) {
            if matches!(start.host, Host::Launching { .. }) {
                start.host = Host::Unknown;
            }
            start.failure = Some(reason);
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.end(NOT_FINISHED.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: HostIdentity = HostIdentity {
        session_host_pid: 40,
        program_pid: 42,
    };
    const OTHER_HOST: HostIdentity = HostIdentity {
        session_host_pid: 50,
        program_pid: 52,
    };

    fn told(start: &StartId, identity: HostIdentity) -> Told {
        Told {
            start: start.as_str().to_owned(),
            identity,
        }
    }

    fn begun() -> (Arc<HubStart>, StartId, Attempt) {
        let start = Arc::new(HubStart::default());
        let id = StartId::random().unwrap();
        let attempt = start.begin(id.clone()).unwrap();
        (start, id, attempt)
    }

    #[test]
    fn a_session_is_the_started_one_by_the_start_and_the_session_host_together() {
        let (start, id, attempt) = begun();
        assert_eq!(attempt.launched(Some(HOST)), None);

        let other_start = StartId::random().unwrap();
        assert!(!start.registered(&told(&other_start, HOST), "other"));
        assert!(!start.registered(&told(&id, OTHER_HOST), "other"));
        assert!(!attempt.has_registered());

        assert!(start.registered(&told(&id, HOST), "hub"));
        assert!(attempt.has_registered());
    }

    #[test]
    fn a_session_that_registers_before_the_start_came_back_is_checked_then() {
        let (start, id, attempt) = begun();
        assert!(!start.registered(&told(&id, HOST), "hub"));
        assert_eq!(start.unchecked_session().as_deref(), Some("hub"));

        assert_eq!(attempt.launched(Some(HOST)).as_deref(), Some("hub"));
        assert_eq!(start.unchecked_session(), None);

        let (start, id, attempt) = begun();
        assert!(!start.registered(&told(&id, OTHER_HOST), "other"));
        assert_eq!(attempt.launched(Some(HOST)), None);
    }

    #[test]
    fn no_session_is_the_started_one_when_the_session_host_is_not_known() {
        let (start, id, attempt) = begun();
        assert!(!start.registered(&told(&id, HOST), "hub"));

        assert_eq!(attempt.launched(None), None);

        assert_eq!(start.unchecked_session(), None);
        assert!(!start.registered(&told(&id, HOST), "hub"));
    }

    #[test]
    fn one_start_is_under_way_at_a_time_and_a_new_one_takes_the_place_of_a_failed_one() {
        let (start, _, first) = begun();
        assert!(start.begin(StartId::random().unwrap()).is_none());

        first.fail("no".to_owned());
        assert_eq!(start.failure().as_deref(), Some("no"));

        let second = start.begin(StartId::random().unwrap()).unwrap();
        assert_eq!(start.failure(), None);
        assert!(second.is_under_way());
    }

    #[test]
    fn the_session_of_a_failed_start_is_still_known() {
        let (start, id, attempt) = begun();
        attempt.launched(Some(HOST));
        attempt.fail("slow".to_owned());

        assert!(start.registered(&told(&id, HOST), "hub"));
    }

    #[test]
    fn a_start_that_is_forgotten_ends_without_a_failure() {
        let (start, _, attempt) = begun();
        start.forget();
        assert!(!attempt.is_under_way());

        drop(attempt);

        assert_eq!(start.failure(), None);
    }

    #[test]
    fn a_start_whose_task_ends_has_failed() {
        let (start, _, attempt) = begun();

        drop(attempt);

        assert_eq!(start.failure().as_deref(), Some(NOT_FINISHED));
        assert!(!start.is_under_way());
    }
}
