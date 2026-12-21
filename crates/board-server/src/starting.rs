//! The starts this server made, remembered with the identity of their session hosts, and which of
//! them are starting sessions: session hosts that still answer under their names with the identity
//! remembered at the start, and to which no live session is linked.
//!
//! Which remembered starts are starting sessions is worked out at each use and never stored.
//! Nothing is written to the state directory: a restart forgets every start.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use board_session_host::client::ClientError;
use board_session_host::protocol::{SessionInfo, SessionLocation};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use futures_util::future::join_all;
use serde::Serialize;

use crate::session_hosts;

/// How long a remembered start's session host has to send its session information.
const ASK_TIMEOUT: Duration = Duration::from_secs(2);

/// Which session host a start started. A later session host under the same name has another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HostIdentity {
    pub session_host_pid: u32,
    pub program_pid: u32,
}

impl HostIdentity {
    /// The identity a session host announces, `None` when it does not report its own process id.
    pub fn of(info: &SessionInfo) -> Option<Self> {
        Some(Self {
            session_host_pid: *info.session_host_pids.first()?,
            program_pid: info.program_pid,
        })
    }
}

/// A start that succeeded, as remembered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RememberedStart {
    pub identity: HostIdentity,
    pub location: SessionLocation,
    /// The directory the start asked for.
    pub directory: String,
}

/// A starting session as `GET /api/board` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ListedStart {
    pub name: SessionName,
    pub location: SessionLocation,
    pub directory: String,
}

/// The remembered starts whose session hosts answered with the identity remembered for them, by
/// name.
#[derive(Debug, Default)]
pub(crate) struct Answering(BTreeMap<SessionName, HostIdentity>);

/// The remembered starts, behind a lock of their own. It is never held across an await and never
/// takes the board-write lock, so that lock may be held while taking it.
#[derive(Debug, Default)]
pub(crate) struct StartingSessions {
    remembered: Mutex<HashMap<SessionName, RememberedStart>>,
}

impl StartingSessions {
    fn remembered(&self) -> MutexGuard<'_, HashMap<SessionName, RememberedStart>> {
        // Every change to the map leaves it whole, so a request that panicked leaves nothing
        // half-done behind.
        self.remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Remembers the start of session `name`, in place of an earlier one under that name.
    pub fn remember(&self, name: SessionName, start: RememberedStart) {
        self.remembered().insert(name, start);
    }

    /// Forgets the start of session `name` if it is still the one of the session host `identity`,
    /// so that a newer start under that name stays remembered.
    pub fn forget(&self, name: &SessionName, identity: HostIdentity) {
        let mut remembered = self.remembered();
        if remembered
            .get(name)
            .is_some_and(|start| start.identity == identity)
        {
            remembered.remove(name);
        }
    }

    /// Asks the session host of every remembered start in `sockets` for its session information,
    /// all at once, each within [`ASK_TIMEOUT`]. It is asked before the board-write lock is taken,
    /// as session hosts may take a while to answer, and nothing is asked when nothing is
    /// remembered.
    pub async fn ask(&self, sockets: &SocketDirectory) -> Answering {
        self.ask_with(|name| async move { session_hosts::session_info(sockets, &name).await })
            .await
    }

    /// Asks as [`Self::ask`] does, with `ask` for the question to one session host. A start whose
    /// session host is gone, or answers with another identity, is forgotten; one whose session
    /// host does not answer in time or answers what cannot be read is kept, and is not answering
    /// this time.
    async fn ask_with<Asked>(&self, ask: impl Fn(SessionName) -> Asked) -> Answering
    where
        Asked: Future<Output = Result<SessionInfo, ClientError>>,
    {
        let asked: Vec<(SessionName, HostIdentity)> = self
            .remembered()
            .iter()
            .map(|(name, start)| (name.clone(), start.identity))
            .collect();
        let replies = join_all(asked.into_iter().map(|(name, identity)| {
            let reply = tokio::time::timeout(ASK_TIMEOUT, ask(name.clone()));
            async move {
                let reply = reply.await.unwrap_or(Err(ClientError::Timeout));
                (name, identity, reply)
            }
        }))
        .await;
        let mut answering = BTreeMap::new();
        for (name, identity, reply) in replies {
            match reply {
                Ok(info) if HostIdentity::of(&info) == Some(identity) => {
                    answering.insert(name, identity);
                }
                Ok(_) | Err(ClientError::NoSuchSession(_)) => {
                    tracing::debug!("session {name} is no longer the one the board started");
                    self.forget(&name, identity);
                }
                Err(error) => {
                    tracing::debug!("the session host of started session {name}: {error}");
                }
            }
        }
        Answering(answering)
    }

    /// The starting sessions among `answering`, sorted by name: those still remembered with the
    /// identity that answered, to which `linked` finds no live session linked. A start to which a
    /// live session is linked stays remembered.
    ///
    /// # Errors
    ///
    /// Returns what `linked` returns.
    pub fn listed<E>(
        &self,
        answering: &Answering,
        mut linked: impl FnMut(&SessionName) -> Result<bool, E>,
    ) -> Result<Vec<ListedStart>, E> {
        let candidates: Vec<ListedStart> = {
            let remembered = self.remembered();
            answering
                .0
                .iter()
                .filter_map(|(name, identity)| {
                    let start = remembered.get(name)?;
                    (start.identity == *identity).then(|| ListedStart {
                        name: name.clone(),
                        location: start.location,
                        directory: start.directory.clone(),
                    })
                })
                .collect()
        };
        let mut listed = Vec::new();
        for candidate in candidates {
            if !linked(&candidate.name)? {
                listed.push(candidate);
            }
        }
        Ok(listed)
    }

    #[cfg(test)]
    pub fn is_remembered(&self, name: &SessionName) -> bool {
        self.remembered().contains_key(name)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::convert::Infallible;

    use board_session_host::Size;
    use board_session_host::protocol::ProtocolError;
    use serde_json::json;

    use super::*;

    fn name(text: &str) -> SessionName {
        text.parse().unwrap()
    }

    const STARTED: HostIdentity = HostIdentity {
        session_host_pid: 4240,
        program_pid: 4242,
    };

    fn started(location: SessionLocation, directory: &str) -> RememberedStart {
        RememberedStart {
            identity: STARTED,
            location,
            directory: directory.to_owned(),
        }
    }

    fn info(name: &SessionName, identity: HostIdentity) -> SessionInfo {
        SessionInfo {
            name: name.to_string(),
            location: SessionLocation::Host,
            directory: "/work".to_owned(),
            program_pid: identity.program_pid,
            session_host_pids: vec![identity.session_host_pid, 1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
        }
    }

    /// Session hosts that all answer with `identity`.
    fn answering_as(
        identity: HostIdentity,
    ) -> impl Fn(SessionName) -> std::future::Ready<Result<SessionInfo, ClientError>> {
        move |name| std::future::ready(Ok(info(&name, identity)))
    }

    /// The starting sessions while no live session is linked to any start.
    fn listed(starting: &StartingSessions, answering: &Answering) -> Vec<ListedStart> {
        starting
            .listed(answering, |_| Ok::<_, Infallible>(false))
            .unwrap()
    }

    fn is_remembered(starting: &StartingSessions, text: &str) -> bool {
        starting.is_remembered(&name(text))
    }

    #[tokio::test]
    async fn a_start_whose_session_host_answers_as_started_is_listed_and_kept() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Cage, "/work/app"));

        let answering = starting.ask_with(answering_as(STARTED)).await;

        assert_eq!(
            listed(&starting, &answering),
            [ListedStart {
                name: name("app"),
                location: SessionLocation::Cage,
                directory: "/work/app".to_owned(),
            }]
        );
        assert!(is_remembered(&starting, "app"));
    }

    #[tokio::test]
    async fn starting_sessions_are_listed_by_name() {
        let starting = StartingSessions::default();
        for text in ["web", "app.2", "app"] {
            starting.remember(name(text), started(SessionLocation::Host, "/work"));
        }

        let answering = starting.ask_with(answering_as(STARTED)).await;

        let names: Vec<SessionName> = listed(&starting, &answering)
            .into_iter()
            .map(|start| start.name)
            .collect();
        assert_eq!(names, [name("app"), name("app.2"), name("web")]);
    }

    #[tokio::test]
    async fn a_start_whose_session_host_is_gone_is_forgotten() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Host, "/work/app"));

        let answering = starting
            .ask_with(|name| std::future::ready(Err(ClientError::NoSuchSession(name))))
            .await;

        assert_eq!(listed(&starting, &answering), []);
        assert!(!is_remembered(&starting, "app"));
    }

    #[tokio::test]
    async fn a_start_whose_name_another_session_host_answers_under_is_forgotten() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Host, "/work/app"));
        starting.remember(name("web"), started(SessionLocation::Host, "/work/web"));
        let another = [
            HostIdentity {
                session_host_pid: 5000,
                ..STARTED
            },
            HostIdentity {
                program_pid: 5002,
                ..STARTED
            },
        ];

        let answering = starting
            .ask_with(|asked: SessionName| {
                let identity = if asked == name("app") {
                    another[0]
                } else {
                    another[1]
                };
                std::future::ready(Ok(info(&asked, identity)))
            })
            .await;

        assert_eq!(listed(&starting, &answering), []);
        assert!(!is_remembered(&starting, "app"));
        assert!(!is_remembered(&starting, "web"));
    }

    #[tokio::test]
    async fn a_session_host_that_does_not_report_its_own_pid_is_another_one() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Host, "/work/app"));

        let answering = starting
            .ask_with(|name| {
                let mut info = info(&name, STARTED);
                info.session_host_pids.clear();
                std::future::ready(Ok(info))
            })
            .await;

        assert_eq!(listed(&starting, &answering), []);
        assert!(!is_remembered(&starting, "app"));
    }

    #[tokio::test]
    async fn a_start_whose_session_host_does_not_answer_is_kept_but_not_listed() {
        let starting = StartingSessions::default();
        for text in ["slow", "silent", "garbled"] {
            starting.remember(name(text), started(SessionLocation::Host, "/work"));
        }

        let answering = starting
            .ask_with(|asked: SessionName| {
                let error = match asked.as_str() {
                    "slow" => ClientError::Timeout,
                    "silent" => ClientError::NotAnswering(asked.clone()),
                    _ => ClientError::Protocol(ProtocolError::TruncatedFrame),
                };
                std::future::ready(Err(error))
            })
            .await;

        assert_eq!(listed(&starting, &answering), []);
        for text in ["slow", "silent", "garbled"] {
            assert!(is_remembered(&starting, text), "{text}");
        }
    }

    #[tokio::test]
    async fn a_session_host_that_takes_too_long_is_not_waited_for() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Host, "/work/app"));

        let answering = starting
            .ask_with(|_| std::future::pending::<Result<SessionInfo, ClientError>>())
            .await;

        assert_eq!(listed(&starting, &answering), []);
        assert!(is_remembered(&starting, "app"));
    }

    #[tokio::test]
    async fn nothing_is_asked_when_nothing_is_remembered() {
        let starting = StartingSessions::default();
        let asked = Cell::new(0);

        let answering = starting
            .ask_with(|name| {
                asked.set(asked.get() + 1);
                std::future::ready(Err(ClientError::NoSuchSession(name)))
            })
            .await;

        assert_eq!(asked.get(), 0);
        assert_eq!(listed(&starting, &answering), []);
    }

    #[tokio::test]
    async fn a_start_a_live_session_is_linked_to_is_not_listed_and_stays_remembered() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Host, "/work/app"));
        starting.remember(name("web"), started(SessionLocation::Host, "/work/web"));
        let answering = starting.ask_with(answering_as(STARTED)).await;

        let listed = starting
            .listed(&answering, |name| {
                Ok::<_, Infallible>(name.as_str() == "app")
            })
            .unwrap();

        let names: Vec<&str> = listed.iter().map(|start| start.name.as_str()).collect();
        assert_eq!(names, ["web"]);
        assert!(is_remembered(&starting, "app"));
    }

    #[tokio::test]
    async fn a_start_remembered_anew_while_its_name_was_asked_is_neither_listed_nor_forgotten() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Host, "/work/app"));
        let newer = HostIdentity {
            session_host_pid: 6000,
            program_pid: 6002,
        };

        let answering = starting
            .ask_with(|name| {
                starting.remember(
                    name.clone(),
                    RememberedStart {
                        identity: newer,
                        location: SessionLocation::Host,
                        directory: "/work/app".to_owned(),
                    },
                );
                std::future::ready(Err(ClientError::NoSuchSession(name)))
            })
            .await;

        assert_eq!(listed(&starting, &answering), []);
        assert_eq!(
            starting
                .remembered()
                .get(&name("app"))
                .map(|start| start.identity),
            Some(newer)
        );
    }

    #[tokio::test]
    async fn a_listed_start_shows_its_name_location_and_directory() {
        let starting = StartingSessions::default();
        starting.remember(name("app"), started(SessionLocation::Cage, "/work/app"));
        let answering = starting.ask_with(answering_as(STARTED)).await;

        assert_eq!(
            serde_json::to_value(listed(&starting, &answering)).unwrap(),
            json!([{"name": "app", "location": "cage", "directory": "/work/app"}])
        );
    }
}
