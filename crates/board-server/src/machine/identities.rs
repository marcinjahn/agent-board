//! Which processes are the session host and the program of each live session.
//!
//! The session host is asked, which can take a while, so it is never done while a sample is taken.
//! Once confirmed, an identity needs no answer any more: the processes alone tell whether it holds.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use board_core::board::Link;
use board_session_host::client::ClientError;
use board_session_host::protocol::{SessionInfo, SessionLocation};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use futures_util::future::join_all;
use tokio::time::Instant;

use super::processes::{self, ProcessKey, ProcessTable};
use crate::session_hosts::{self, ASK_TIMEOUT};
use crate::starting::HostIdentity;

/// How long a session host that did not confirm its session is left alone.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SessionIdentity {
    pub session_host: ProcessKey,
    pub program: ProcessKey,
    pub location: SessionLocation,
}

/// What is known of the identity of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// Its session host has not been asked yet, or its first answer is awaited.
    Awaited,
    /// Its session host was asked and did not confirm it, or has ended since.
    NotConfirmed,
    Confirmed(SessionIdentity),
}

/// The part of a session's link that says which session host it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Linked {
    name: String,
    program_pid: u32,
    location: String,
}

impl From<&Link> for Linked {
    fn from(link: &Link) -> Self {
        Self {
            name: link.name.clone(),
            program_pid: link.program_pid,
            location: link.location.clone(),
        }
    }
}

#[derive(Debug)]
struct Followed {
    linked: Linked,
    standing: Standing,
    /// When its session host may be asked again, `None` for at once.
    ask_from: Option<Instant>,
}

/// The identities of the live sessions, by session id. They are in memory only.
#[derive(Debug, Default)]
pub(super) struct Identities {
    followed: Mutex<HashMap<String, Followed>>,
}

impl Identities {
    /// Follows exactly the sessions of `live`, given as session id and link: one that is not
    /// among them is forgotten, and one whose link leads to another program starts anew.
    pub fn follow<'a>(&self, live: impl IntoIterator<Item = (&'a str, &'a Link)>) {
        let mut followed = self.lock();
        let mut earlier = std::mem::take(&mut *followed);
        for (sid, link) in live {
            let linked = Linked::from(link);
            let kept = earlier
                .remove(sid)
                .filter(|session| session.linked == linked);
            followed.insert(
                sid.to_owned(),
                kept.unwrap_or(Followed {
                    linked,
                    standing: Standing::Awaited,
                    ask_from: None,
                }),
            );
        }
    }

    /// Drops the identities whose session host is not in `table`.
    pub fn drop_ended(&self, table: &ProcessTable) {
        for session in self.lock().values_mut() {
            if let Standing::Confirmed(identity) = session.standing
                && table.find(identity.session_host).is_none()
            {
                session.standing = Standing::NotConfirmed;
                session.ask_from = None;
            }
        }
    }

    /// What is known of session `sid`. One that is not followed is not confirmed.
    pub fn standing(&self, sid: &str) -> Standing {
        self.lock()
            .get(sid)
            .map_or(Standing::NotConfirmed, |session| session.standing)
    }

    /// Asks the session hosts of all sessions that are due, all at once, and keeps each answer as
    /// it comes. Without `sockets` none can be confirmed.
    pub async fn confirm(&self, sockets: Option<&SocketDirectory>, proc_directory: &Path) {
        let ask = |name: SessionName| async move {
            match sockets {
                Some(sockets) => session_hosts::session_info(sockets, &name).await,
                None => Err(ClientError::NoSuchSession(name)),
            }
        };
        self.confirm_with(ask, proc_directory).await;
    }

    /// Confirms as [`Self::confirm`] does, with `ask` for the question to one session host.
    async fn confirm_with<Asked>(&self, ask: impl Fn(SessionName) -> Asked, proc_directory: &Path)
    where
        Asked: Future<Output = Result<SessionInfo, ClientError>>,
    {
        join_all(self.take_due().into_iter().map(|(sid, linked)| {
            // No session host can have a name that is not valid.
            let reply = linked.name.parse::<SessionName>().ok().map(&ask);
            async move {
                let identity = match reply {
                    Some(reply) => identity(reply, linked.program_pid, proc_directory).await,
                    None => None,
                };
                self.note(&sid, &linked, identity);
            }
        }))
        .await;
    }

    /// The sessions whose session host is to be asked now. They are not due again for a while,
    /// also if the answer is never noted.
    fn take_due(&self) -> Vec<(String, Linked)> {
        let now = Instant::now();
        self.lock()
            .iter_mut()
            .filter(|(_, session)| {
                !matches!(session.standing, Standing::Confirmed(_))
                    && session.ask_from.is_none_or(|from| from <= now)
            })
            .map(|(sid, session)| {
                session.ask_from = Some(now + ASK_AGAIN_AFTER);
                (sid.clone(), session.linked.clone())
            })
            .collect()
    }

    /// Keeps what asking for `linked` gave, unless the session is gone or linked anew meanwhile.
    fn note(&self, sid: &str, linked: &Linked, identity: Option<SessionIdentity>) {
        let mut followed = self.lock();
        let Some(session) = followed
            .get_mut(sid)
            .filter(|session| session.linked == *linked)
        else {
            return;
        };
        session.standing = identity.map_or(Standing::NotConfirmed, Standing::Confirmed);
        session.ask_from = Some(Instant::now() + ASK_AGAIN_AFTER);
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Followed>> {
        // Every change leaves the map whole, so what a panicked holder left is whole.
        self.followed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The identity that `reply` announces, if it comes in time, is of the program `program_pid`, and
/// the processes bear it out.
async fn identity(
    reply: impl Future<Output = Result<SessionInfo, ClientError>>,
    program_pid: u32,
    proc_directory: &Path,
) -> Option<SessionIdentity> {
    let info = tokio::time::timeout(ASK_TIMEOUT, reply).await.ok()?.ok()?;
    let announced = HostIdentity::of(&info).filter(|host| host.program_pid == program_pid)?;
    let proc_directory = proc_directory.to_owned();
    let (session_host, program) = tokio::task::spawn_blocking(move || {
        let session_host = processes::read(&proc_directory, announced.session_host_pid)?;
        let program = processes::read(&proc_directory, announced.program_pid)?;
        // Had the session host ended and its pid been used again, the program would have another
        // parent.
        (program.parent == session_host.key.pid).then_some((session_host.key, program.key))
    })
    .await
    .ok()??;
    Some(SessionIdentity {
        session_host,
        program,
        location: info.location,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;

    use board_session_host::Size;
    use board_session_host::protocol::SessionKind;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);
    const SESSION_HOST: ProcessKey = ProcessKey {
        pid: 4240,
        started: 500,
    };
    const PROGRAM: ProcessKey = ProcessKey {
        pid: 4242,
        started: 510,
    };
    const CONFIRMED: Standing = Standing::Confirmed(SessionIdentity {
        session_host: SESSION_HOST,
        program: PROGRAM,
        location: SessionLocation::Host,
    });

    fn link(name: &str) -> Link {
        Link {
            name: name.to_owned(),
            program_pid: PROGRAM.pid,
            location: "host".to_owned(),
            cwd: "/work".to_owned(),
            takes_deliveries: false,
        }
    }

    fn info(name: SessionName) -> SessionInfo {
        SessionInfo {
            name: name.into(),
            kind: SessionKind::Claude,
            location: SessionLocation::Host,
            directory: "/work".to_owned(),
            program_pid: PROGRAM.pid,
            session_host_pids: vec![SESSION_HOST.pid, 1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: false,
            resumed_start: None,
        }
    }

    type Reply = Result<SessionInfo, ClientError>;

    fn answers(name: SessionName) -> std::future::Ready<Reply> {
        std::future::ready(Ok(info(name)))
    }

    fn does_not_answer(name: SessionName) -> std::future::Ready<Reply> {
        std::future::ready(Err(ClientError::NotAnswering(name)))
    }

    /// A made-up `/proc` with the session host and the program, whose parent is `parent`.
    fn proc_with_parent(parent: u32) -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        for (key, parent) in [(SESSION_HOST, 1), (PROGRAM, parent)] {
            let path = directory.path().join(key.pid.to_string());
            fs::create_dir(&path).unwrap();
            let stat = format!(
                "{} (made up) S {parent} 1 1 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 {} 0 0\n",
                key.pid, key.started
            );
            fs::write(path.join("stat"), stat).unwrap();
        }
        directory
    }

    fn proc() -> tempfile::TempDir {
        proc_with_parent(SESSION_HOST.pid)
    }

    /// Identities that follow the session `s`, linked to the session host `app`.
    fn following() -> Identities {
        let identities = Identities::default();
        identities.follow([("s", &link("app"))]);
        identities
    }

    /// Whether any session host is asked now, none of which answers.
    async fn asks(identities: &Identities, proc: &tempfile::TempDir) -> bool {
        let asked = Cell::new(false);
        let ask = |name| {
            asked.set(true);
            does_not_answer(name)
        };
        identities.confirm_with(ask, proc.path()).await;
        asked.into_inner()
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_host_that_runs_the_linked_program_is_confirmed() {
        let (identities, proc) = (following(), proc());
        assert_eq!(identities.standing("s"), Standing::Awaited);

        identities.confirm_with(answers, proc.path()).await;

        assert_eq!(identities.standing("s"), CONFIRMED);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_that_does_not_fit_the_link_confirms_nothing() {
        let another_program = |name: SessionName| {
            let program_pid = PROGRAM.pid + 1;
            std::future::ready(Ok(SessionInfo {
                program_pid,
                ..info(name)
            }))
        };
        let no_pids = |name: SessionName| {
            std::future::ready(Ok(SessionInfo {
                session_host_pids: Vec::new(),
                ..info(name)
            }))
        };
        let proc = proc();

        let identities = following();
        identities.confirm_with(another_program, proc.path()).await;
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);

        let identities = following();
        identities.confirm_with(no_pids, proc.path()).await;
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_that_is_no_child_of_the_session_host_is_refused() {
        let (identities, proc) = (following(), proc_with_parent(1));
        identities.confirm_with(answers, proc.path()).await;
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);
    }

    #[tokio::test(start_paused = true)]
    async fn processes_that_are_not_there_confirm_nothing() {
        let (identities, proc) = (following(), tempfile::tempdir().unwrap());
        identities.confirm_with(answers, proc.path()).await;
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_confirmed_without_a_directory_of_control_sockets() {
        let (identities, proc) = (following(), proc());
        identities.confirm(None, proc.path()).await;
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_host_that_did_not_answer_is_asked_again_after_thirty_seconds() {
        let (identities, proc) = (following(), proc());
        assert!(asks(&identities, &proc).await);
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);

        tokio::time::advance(29 * SECOND).await;
        assert!(!asks(&identities, &proc).await);

        tokio::time::advance(SECOND).await;
        identities.confirm_with(answers, proc.path()).await;
        assert_eq!(identities.standing("s"), CONFIRMED);
    }

    #[tokio::test(start_paused = true)]
    async fn a_confirmed_session_host_is_not_asked_again() {
        let (identities, proc) = (following(), proc());
        identities.confirm_with(answers, proc.path()).await;

        tokio::time::advance(3600 * SECOND).await;

        assert!(!asks(&identities, &proc).await);
        assert_eq!(identities.standing("s"), CONFIRMED);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_host_that_does_not_answer_delays_no_other() {
        let (identities, proc) = (Identities::default(), proc());
        identities.follow([("silent", &link("silent")), ("s", &link("app"))]);
        let ask = |name: SessionName| async move {
            if name.as_str() == "silent" {
                std::future::pending::<()>().await;
            }
            answers(name).await
        };

        let begun = Instant::now();
        let watching = async {
            tokio::time::sleep(SECOND).await;
            assert_eq!(identities.standing("s"), CONFIRMED);
            assert_eq!(identities.standing("silent"), Standing::Awaited);
        };
        tokio::join!(identities.confirm_with(ask, proc.path()), watching);

        assert_eq!(identities.standing("silent"), Standing::NotConfirmed);
        assert!(begun.elapsed() < ASK_TIMEOUT + SECOND);
    }

    #[tokio::test(start_paused = true)]
    async fn an_identity_ends_with_its_session_host() {
        let (identities, proc) = (following(), proc());
        identities.confirm_with(answers, proc.path()).await;
        identities.drop_ended(&processes::walk(proc.path()).unwrap());
        assert_eq!(identities.standing("s"), CONFIRMED);

        let used_again = processes::Process {
            key: ProcessKey {
                started: SESSION_HOST.started + 1,
                ..SESSION_HOST
            },
            parent: 1,
            own: 0,
            waited: 0,
        };
        identities.drop_ended(&[used_again].into_iter().collect());
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);

        identities.confirm_with(answers, proc.path()).await;
        assert_eq!(identities.standing("s"), CONFIRMED);
        identities.drop_ended(&ProcessTable::default());
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_to_another_program_is_confirmed_anew_at_once() {
        let proc = proc();
        let changed = [
            link("web"),
            Link {
                program_pid: PROGRAM.pid + 1,
                ..link("app")
            },
            Link {
                location: "cage".to_owned(),
                ..link("app")
            },
        ];
        for link in changed {
            let identities = following();
            identities.confirm_with(answers, proc.path()).await;

            identities.follow([("s", &link)]);

            assert_eq!(identities.standing("s"), Standing::Awaited, "{link:?}");
            assert!(asks(&identities, &proc).await, "{link:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_with_another_working_directory_keeps_its_identity() {
        let (identities, proc) = (following(), proc());
        identities.confirm_with(answers, proc.path()).await;

        let moved = Link {
            cwd: "/work/elsewhere".to_owned(),
            ..link("app")
        };
        identities.follow([("s", &moved)]);

        assert_eq!(identities.standing("s"), CONFIRMED);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_for_a_link_that_changed_meanwhile_is_not_kept() {
        let (identities, proc) = (following(), proc());
        let ask = |name| {
            identities.follow([("s", &link("web"))]);
            answers(name)
        };
        identities.confirm_with(ask, proc.path()).await;
        assert_eq!(identities.standing("s"), Standing::Awaited);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_is_no_longer_live_is_forgotten() {
        let (identities, proc) = (following(), proc());
        identities.confirm_with(answers, proc.path()).await;

        identities.follow([]);
        assert_eq!(identities.standing("s"), Standing::NotConfirmed);

        identities.follow([("s", &link("app"))]);
        assert_eq!(identities.standing("s"), Standing::Awaited);
    }
}
