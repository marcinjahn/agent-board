//! The sessions the server is ending, and how each ending went.
//!
//! This is not kept across restarts: a restart forgets the endings, and the page shows the
//! sessions as they are.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use board_session_host::end::{EndError, Ended};
use board_session_host::socket_dir::SessionName;
use serde_json::{Value, json};

/// How long a session that has ended is still shown as ended while it keeps running.
const ENDED_SHOWN_FOR: Duration = Duration::from_secs(30);

#[derive(Debug)]
enum Entry {
    /// An ending is under way. It holds the remote address of each request for it, the one that
    /// started it first.
    Ending {
        requests: Vec<Option<IpAddr>>,
    },
    Ended {
        at: Instant,
    },
    Failed {
        reason: String,
    },
}

/// What an ending is of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum EndingKey {
    /// The session with this `sid`.
    Session(String),
    /// The starting session of this name.
    Starting(SessionName),
}

/// Whether a request started an ending or joined one that was under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Begun {
    Started,
    Joined,
}

/// How an ending went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    Ended,
    Killed,
    Gone,
    Failed(String),
}

impl Outcome {
    /// How ending session `name` went, from what [`end_session`] returned. `podman_found` is
    /// whether the server found `podman`, which the forced stage of a cage session needs.
    ///
    /// [`end_session`]: board_session_host::end::end_session
    pub fn of(result: Result<Ended, EndError>, podman_found: bool, name: &SessionName) -> Self {
        match result {
            Ok(Ended::Politely | Ended::AlreadyEnding) => Self::Ended,
            Ok(Ended::ByForce) => Self::Killed,
            Err(EndError::UnknownName { .. }) => Self::Gone,
            Err(EndError::ContainerNotRemoved { .. }) if !podman_found => Self::Failed(format!(
                "cannot remove the container of session {name}, so it was left running: podman \
                 was not found on the board server's PATH; end it with agent-board kill \
                 {name} in a terminal on the host"
            )),
            Err(error) => Self::Failed(error.to_string()),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ended => "ended",
            Self::Killed => "killed",
            Self::Gone => "gone",
            Self::Failed(_) => "failed",
        }
    }

    /// Why the ending failed, if it did.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Failed(reason) => Some(reason),
            Self::Ended | Self::Killed | Self::Gone => None,
        }
    }
}

/// The ending of every session and starting session that has one, behind a lock of its own. It is never held across an
/// await and never takes the board-write lock, so that lock may be held while taking it.
#[derive(Debug, Default)]
pub(crate) struct Endings {
    entries: Mutex<HashMap<EndingKey, Entry>>,
}

impl Endings {
    fn entries(&self) -> MutexGuard<'_, HashMap<EndingKey, Entry>> {
        // Every change to the map leaves it whole, so a request that panicked leaves nothing
        // half-done behind.
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes a request to end what `key` names. It joins the ending under way, if there is one;
    /// otherwise it starts one, which also clears an earlier failure.
    pub fn begin(&self, key: &EndingKey, remote: Option<IpAddr>) -> Begun {
        let mut entries = self.entries();
        if let Some(Entry::Ending { requests }) = entries.get_mut(key) {
            requests.push(remote);
            return Begun::Joined;
        }
        entries.insert(
            key.clone(),
            Entry::Ending {
                requests: vec![remote],
            },
        );
        Begun::Started
    }

    /// Notes how the ending went, and returns the remote address of each request for it, the one
    /// that started it first. There are none when no ending was under way. The ending of a
    /// starting session is forgotten, as nothing shows how it went.
    pub fn finish(&self, key: &EndingKey, outcome: &Outcome, now: Instant) -> Vec<Option<IpAddr>> {
        let mut entries = self.entries();
        let requests = match entries.remove(key) {
            Some(Entry::Ending { requests }) => requests,
            Some(Entry::Ended { .. } | Entry::Failed { .. }) | None => Vec::new(),
        };
        if matches!(key, EndingKey::Starting(_)) {
            return requests;
        }
        let entry = match outcome {
            Outcome::Ended | Outcome::Killed | Outcome::Gone => Entry::Ended { at: now },
            Outcome::Failed(reason) => Entry::Failed {
                reason: reason.clone(),
            },
        };
        entries.insert(key.clone(), entry);
        requests
    }

    /// Whether the session is being ended right now.
    pub fn is_under_way(&self, sid: &str) -> bool {
        let key = EndingKey::Session(sid.to_owned());
        matches!(self.entries().get(&key), Some(Entry::Ending { .. }))
    }

    /// What the session shows of its ending, if anything. `live` is whether the session still
    /// runs: an ending that is over is shown only while it does, and what is no longer shown is
    /// forgotten.
    pub fn shown(&self, sid: &str, live: bool, now: Instant) -> Option<Value> {
        let key = EndingKey::Session(sid.to_owned());
        let mut entries = self.entries();
        let shown = match entries.get(&key)? {
            Entry::Ending { .. } => Some(json!({ "state": "ending" })),
            Entry::Ended { at } => (live && now.saturating_duration_since(*at) < ENDED_SHOWN_FOR)
                .then(|| json!({ "state": "ended" })),
            Entry::Failed { reason } => {
                live.then(|| json!({ "state": "failed", "reason": reason }))
            }
        };
        if shown.is_none() {
            entries.remove(&key);
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const SID: &str = "sid";

    fn session() -> EndingKey {
        EndingKey::Session(SID.to_owned())
    }

    fn starting() -> EndingKey {
        EndingKey::Starting(SID.parse().unwrap())
    }

    const FIRST: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 1)));
    const SECOND: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 2)));

    #[test]
    fn a_first_request_starts_and_the_next_joins() {
        let endings = Endings::default();
        assert_eq!(endings.begin(&session(), FIRST), Begun::Started);
        assert_eq!(endings.begin(&session(), None), Begun::Joined);
        assert_eq!(endings.begin(&session(), SECOND), Begun::Joined);

        let requests = endings.finish(&session(), &Outcome::Ended, Instant::now());
        assert_eq!(requests, [FIRST, None, SECOND]);
    }

    #[test]
    fn finishing_without_an_ending_returns_no_requests() {
        let endings = Endings::default();
        assert_eq!(
            endings.finish(&session(), &Outcome::Gone, Instant::now()),
            []
        );
    }

    #[test]
    fn finishing_twice_returns_the_requests_once() {
        let endings = Endings::default();
        endings.begin(&session(), FIRST);
        let now = Instant::now();
        assert_eq!(endings.finish(&session(), &Outcome::Ended, now), [FIRST]);
        assert_eq!(endings.finish(&session(), &Outcome::Ended, now), []);
    }

    #[test]
    fn an_ending_is_shown_live_or_not() {
        let endings = Endings::default();
        let now = Instant::now();
        endings.begin(&session(), None);
        let expected = Some(json!({ "state": "ending" }));
        assert_eq!(endings.shown(SID, true, now), expected);
        assert_eq!(endings.shown(SID, false, now), expected);
        assert_eq!(endings.shown(SID, true, now), expected);
    }

    #[test]
    fn a_session_without_an_ending_shows_nothing() {
        assert_eq!(Endings::default().shown(SID, true, Instant::now()), None);
    }

    #[test]
    fn each_outcome_but_a_failure_shows_ended() {
        for outcome in [Outcome::Ended, Outcome::Killed, Outcome::Gone] {
            let endings = Endings::default();
            let now = Instant::now();
            endings.begin(&session(), None);
            endings.finish(&session(), &outcome, now);
            assert_eq!(
                endings.shown(SID, true, now),
                Some(json!({ "state": "ended" })),
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn ended_is_shown_for_thirty_seconds() {
        let endings = Endings::default();
        let at = Instant::now();
        endings.begin(&session(), None);
        endings.finish(&session(), &Outcome::Killed, at);

        let almost = at + ENDED_SHOWN_FOR.saturating_sub(Duration::from_millis(1));
        assert!(endings.shown(SID, true, almost).is_some());
        assert_eq!(endings.shown(SID, true, at + ENDED_SHOWN_FOR), None);
        assert_eq!(endings.shown(SID, true, at), None, "it was forgotten");
    }

    #[test]
    fn ended_is_not_shown_once_the_session_is_not_live() {
        let endings = Endings::default();
        let at = Instant::now();
        endings.begin(&session(), None);
        endings.finish(&session(), &Outcome::Ended, at);

        assert_eq!(endings.shown(SID, false, at), None);
        assert_eq!(endings.shown(SID, true, at), None, "it was forgotten");
    }

    #[test]
    fn a_failure_is_shown_while_live() {
        let endings = Endings::default();
        let now = Instant::now();
        endings.begin(&session(), None);
        endings.finish(
            &session(),
            &Outcome::Failed("podman is missing".to_owned()),
            now,
        );

        let expected = Some(json!({ "state": "failed", "reason": "podman is missing" }));
        assert_eq!(endings.shown(SID, true, now), expected);
        assert_eq!(
            endings.shown(SID, true, now + Duration::from_secs(3600)),
            expected
        );
    }

    #[test]
    fn a_failure_is_forgotten_once_the_session_is_not_live() {
        let endings = Endings::default();
        let now = Instant::now();
        endings.begin(&session(), None);
        endings.finish(&session(), &Outcome::Failed("no".to_owned()), now);

        assert_eq!(endings.shown(SID, false, now), None);
        assert_eq!(endings.shown(SID, true, now), None);
    }

    #[test]
    fn a_new_request_replaces_a_failure_and_an_ended_entry() {
        let endings = Endings::default();
        let now = Instant::now();
        endings.begin(&session(), None);
        endings.finish(&session(), &Outcome::Failed("no".to_owned()), now);
        assert_eq!(endings.begin(&session(), FIRST), Begun::Started);
        assert_eq!(
            endings.shown(SID, true, now),
            Some(json!({ "state": "ending" }))
        );

        endings.finish(&session(), &Outcome::Ended, now);
        assert_eq!(endings.begin(&session(), SECOND), Begun::Started);
        assert_eq!(endings.finish(&session(), &Outcome::Gone, now), [SECOND]);
    }

    #[test]
    fn an_outcome_says_its_name_and_reason() {
        let failed = Outcome::Failed("why".to_owned());
        assert_eq!(
            [
                Outcome::Ended.as_str(),
                Outcome::Killed.as_str(),
                Outcome::Gone.as_str(),
                failed.as_str(),
            ],
            ["ended", "killed", "gone", "failed"]
        );
        assert_eq!(failed.reason(), Some("why"));
        assert_eq!(Outcome::Killed.reason(), None);
    }

    #[test]
    fn requests_for_a_starting_session_start_and_join() {
        let endings = Endings::default();
        assert_eq!(endings.begin(&starting(), FIRST), Begun::Started);
        assert_eq!(endings.begin(&starting(), SECOND), Begun::Joined);

        let requests = endings.finish(&starting(), &Outcome::Ended, Instant::now());
        assert_eq!(requests, [FIRST, SECOND]);
    }

    #[test]
    fn the_ending_of_a_starting_session_is_forgotten_once_it_is_over() {
        for outcome in [Outcome::Ended, Outcome::Failed("no".to_owned())] {
            let endings = Endings::default();
            endings.begin(&starting(), FIRST);
            endings.finish(&starting(), &outcome, Instant::now());

            assert!(endings.entries().is_empty(), "{outcome:?}");
            assert_eq!(endings.begin(&starting(), SECOND), Begun::Started);
        }
    }

    #[test]
    fn a_session_and_a_starting_session_of_the_same_text_do_not_meet() {
        let endings = Endings::default();
        let now = Instant::now();
        assert_eq!(endings.begin(&starting(), FIRST), Begun::Started);
        assert_eq!(endings.shown(SID, true, now), None);
        assert_eq!(endings.begin(&session(), SECOND), Begun::Started);

        assert_eq!(endings.finish(&starting(), &Outcome::Gone, now), [FIRST]);
        assert_eq!(
            endings.shown(SID, true, now),
            Some(json!({ "state": "ending" }))
        );
        assert_eq!(endings.finish(&session(), &Outcome::Gone, now), [SECOND]);
    }

    fn work() -> SessionName {
        "work".parse().unwrap()
    }

    #[test]
    fn a_session_that_went_has_ended() {
        for ended in [Ended::Politely, Ended::AlreadyEnding] {
            for podman_found in [true, false] {
                assert_eq!(
                    Outcome::of(Ok(ended), podman_found, &work()),
                    Outcome::Ended,
                    "{ended:?} {podman_found}"
                );
            }
        }
    }

    #[test]
    fn a_session_that_needed_the_forced_stage_was_killed() {
        assert_eq!(
            Outcome::of(Ok(Ended::ByForce), true, &work()),
            Outcome::Killed
        );
    }

    #[test]
    fn a_session_already_gone_is_gone() {
        let error = EndError::UnknownName { name: work() };
        assert_eq!(Outcome::of(Err(error), false, &work()), Outcome::Gone);
    }

    #[test]
    fn a_container_left_without_podman_says_how_to_end_it() {
        let error = EndError::ContainerNotRemoved {
            name: work(),
            reason: "podman is not installed".to_owned(),
        };
        assert_eq!(
            Outcome::of(Err(error), false, &work()),
            Outcome::Failed(
                "cannot remove the container of session work, so it was left running: podman \
                 was not found on the board server's PATH; end it with agent-board kill work \
                 in a terminal on the host"
                    .to_owned()
            )
        );
    }

    #[test]
    fn any_other_failure_says_what_ending_said() {
        let errors = [
            EndError::ContainerNotRemoved {
                name: work(),
                reason: "podman rm failed".to_owned(),
            },
            EndError::StillThere { name: work() },
            EndError::NotAnswering { name: work() },
            EndError::Unreachable {
                name: work(),
                reason: "no".to_owned(),
            },
        ];
        for error in errors {
            let text = error.to_string();
            assert_eq!(
                Outcome::of(Err(error), true, &work()),
                Outcome::Failed(text)
            );
        }
        let still_there = EndError::StillThere { name: work() };
        let text = still_there.to_string();
        assert_eq!(
            Outcome::of(Err(still_there), false, &work()),
            Outcome::Failed(text)
        );
    }
}
