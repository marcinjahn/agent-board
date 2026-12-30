//! Watching a started session come up: its launcher's error file and its control socket.

use board_desktop::placement::{SessionWatch, Stopped};
use board_session_host::client::{self, ClientError};
use board_session_host::error_file;
use board_session_host::protocol::SessionInfo;
use board_session_host::socket_dir::{SessionName, SocketDirectory};

use super::failure::StartFailure;
use crate::resumed_starts::ResumedStartId;
use crate::session_hosts::{ASK_TIMEOUT, session_info};
use crate::starting::HostIdentity;

/// Watches the session `name` in `directory`: a report its launcher left stops the wait, and the
/// session is up once its session host answers on the control socket.
pub(crate) struct LauncherWatch<'a> {
    directory: &'a SocketDirectory,
    name: &'a SessionName,
    /// The resumed start the launcher is of, if it is of one.
    resumed_start: Option<&'a ResumedStartId>,
    /// What the session host said first, once it answered.
    answer: Option<SessionInfo>,
    failure: Option<StartFailure>,
}

impl<'a> LauncherWatch<'a> {
    pub const fn new(
        directory: &'a SocketDirectory,
        name: &'a SessionName,
        resumed_start: Option<&'a ResumedStartId>,
    ) -> Self {
        Self {
            directory,
            name,
            resumed_start,
            answer: None,
            failure: None,
        }
    }

    /// The launcher's report that stopped the wait, if one did, or else the one it left since.
    pub fn take_failure(&mut self) -> Option<StartFailure> {
        self.failure.take().or_else(|| self.reported())
    }

    /// Takes the launcher's error file, if it left one.
    pub fn reported(&self) -> Option<StartFailure> {
        match error_file::take(self.directory, self.name) {
            Ok(report) => report.map(StartFailure::from),
            Err(error) => Some(StartFailure::Launcher(format!(
                "its report {} cannot be read: {error}",
                self.directory.error_path(self.name).display()
            ))),
        }
    }

    /// The identity of the session host that answered, `None` before it answered, when it did not
    /// report its own process id or when it is not the one of the resumed start.
    pub fn identity(&self) -> Option<HostIdentity> {
        let answer = self.answer.as_ref()?;
        let is_its_own = self
            .resumed_start
            .is_none_or(|id| id.is_told_by(answer.resumed_start.as_deref()));
        is_its_own.then(|| HostIdentity::of(answer)).flatten()
    }

    /// The session host's session information, asked of it once its control socket exists.
    fn ask(&self) -> Option<SessionInfo> {
        if !self.directory.socket_path(self.name).exists() {
            return None;
        }
        let asked = client::run(async {
            tokio::time::timeout(ASK_TIMEOUT, session_info(self.directory, self.name))
                .await
                .unwrap_or(Err(ClientError::Timeout))
        });
        match asked {
            Ok(info) => Some(info),
            Err(error) => {
                tracing::debug!("session {} does not answer yet: {error}", self.name);
                None
            }
        }
    }
}

impl SessionWatch for LauncherWatch<'_> {
    /// The session host's, as the session it hosts starts in the window.
    fn window_ancestry(&mut self) -> Result<Option<Vec<u32>>, Stopped> {
        if let Some(failure) = self.reported() {
            self.failure = Some(failure);
            return Err(Stopped);
        }
        if self.answer.is_none() {
            self.answer = self.ask();
        }
        Ok(self
            .answer
            .as_ref()
            .map(|info| info.session_host_pids.clone()))
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener as StdUnixListener;
    use std::thread;

    use board_session_host::Size;
    use board_session_host::error_file::ErrorReport;
    use board_session_host::protocol::{self, Hello, Message, Role, SessionKind, SessionLocation};
    use tokio::net::UnixListener;

    use super::*;

    fn directory(runtime: &tempfile::TempDir) -> SocketDirectory {
        let directory = SocketDirectory::new(runtime.path().join("agent-board"));
        directory.ensure().unwrap();
        directory
    }

    fn work() -> SessionName {
        "work".parse().unwrap()
    }

    /// Stands in for the session host of `name`: answers one connection that is a listing with
    /// session information holding `ancestry`, and returns the role it was asked in.
    fn serve_once(
        directory: &SocketDirectory,
        name: &SessionName,
        ancestry: Vec<u32>,
    ) -> thread::JoinHandle<Role> {
        serve_once_telling(directory, name, ancestry, None)
    }

    /// As [`serve_once`], for a session host that tells `resumed_start`.
    fn serve_once_telling(
        directory: &SocketDirectory,
        name: &SessionName,
        ancestry: Vec<u32>,
        resumed_start: Option<String>,
    ) -> thread::JoinHandle<Role> {
        let listener = StdUnixListener::bind(directory.socket_path(name)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let name = name.to_string();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let listener = UnixListener::from_std(listener).unwrap();
                let (mut stream, _) = listener.accept().await.unwrap();
                let opened = protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                    .await
                    .unwrap();
                let info = SessionInfo {
                    name,
                    kind: SessionKind::Claude,
                    location: SessionLocation::Host,
                    directory: "/work".to_owned(),
                    program_pid: 4242,
                    session_host_pids: ancestry,
                    size: Size { cols: 80, rows: 24 },
                    viewers: Vec::new(),
                    size_owner: None,
                    takes_deliveries: false,
                    resumed_start,
                };
                protocol::write_message(&mut stream, &Message::SessionInfo(info))
                    .await
                    .unwrap();
                opened.peer.role
            })
        })
    }

    #[test]
    fn a_session_is_not_up_before_its_control_socket_exists() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory(&runtime);
        let name = work();
        let mut watch = LauncherWatch::new(&directory, &name, None);

        assert_eq!(watch.window_ancestry(), Ok(None));
    }

    #[test]
    fn a_socket_nothing_answers_on_is_not_up_yet() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory(&runtime);
        let name = work();
        drop(StdUnixListener::bind(directory.socket_path(&name)).unwrap());
        let mut watch = LauncherWatch::new(&directory, &name, None);

        assert_eq!(watch.window_ancestry(), Ok(None));
    }

    #[test]
    fn the_session_host_gives_its_ancestry_to_a_listing_once() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory(&runtime);
        let name = work();
        let host = serve_once(&directory, &name, vec![4240, 4100, 1]);
        let mut watch = LauncherWatch::new(&directory, &name, None);

        let first = watch.window_ancestry();
        let role = host.join().unwrap();
        // Nothing answers any more, so the second answer is the one kept.
        let second = watch.window_ancestry();

        assert_eq!(first, Ok(Some(vec![4240, 4100, 1])));
        assert_eq!(second, first);
        assert_eq!(role, Role::Listing);
    }

    #[test]
    fn the_identity_is_the_session_host_s_own_pid_with_its_program_s() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory(&runtime);
        let name = work();
        let host = serve_once(&directory, &name, vec![4240, 4100, 1]);
        let mut watch = LauncherWatch::new(&directory, &name, None);
        assert_eq!(watch.identity(), None);

        watch.window_ancestry().unwrap();
        host.join().unwrap();

        assert_eq!(
            watch.identity(),
            Some(HostIdentity {
                session_host_pid: 4240,
                program_pid: 4242,
            })
        );
    }

    #[test]
    fn a_session_host_without_its_own_pid_has_no_identity() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory(&runtime);
        let name = work();
        let host = serve_once(&directory, &name, Vec::new());
        let mut watch = LauncherWatch::new(&directory, &name, None);

        assert_eq!(watch.window_ancestry(), Ok(Some(Vec::new())));
        host.join().unwrap();

        assert_eq!(watch.identity(), None);
    }

    #[test]
    fn a_resumed_start_has_the_identity_only_of_the_session_host_that_tells_its_id() {
        let id = ResumedStartId::random().unwrap();
        let another = ResumedStartId::random().unwrap();
        for (told, is_its_own) in [
            (Some(id.as_str().to_owned()), true),
            (Some(another.as_str().to_owned()), false),
            (None, false),
        ] {
            let runtime = tempfile::tempdir().unwrap();
            let directory = directory(&runtime);
            let name = work();
            let host = serve_once_telling(&directory, &name, vec![4240], told.clone());
            let mut watch = LauncherWatch::new(&directory, &name, Some(&id));

            assert_eq!(watch.window_ancestry(), Ok(Some(vec![4240])), "{told:?}");
            host.join().unwrap();

            assert_eq!(watch.identity().is_some(), is_its_own, "{told:?}");
        }
    }

    #[test]
    fn the_launcher_s_report_stops_the_watch_and_is_kept() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory(&runtime);
        let name = work();
        let host = serve_once(&directory, &name, vec![4240]);
        let mut watch = LauncherWatch::new(&directory, &name, None);
        assert_eq!(watch.window_ancestry(), Ok(Some(vec![4240])));
        host.join().unwrap();
        error_file::write(&directory, &ErrorReport::ended(&name, 3, b"gone")).unwrap();

        assert_eq!(watch.window_ancestry(), Err(Stopped));

        assert!(!directory.error_path(&name).exists());
        assert_eq!(
            watch.take_failure(),
            Some(StartFailure::Ended {
                exit_code: 3,
                output: "gone".to_owned()
            })
        );
        assert_eq!(watch.take_failure(), None);
    }

    #[test]
    fn an_unreadable_report_still_fails_the_start() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory(&runtime);
        let name = work();
        std::fs::write(directory.error_path(&name), "not json").unwrap();
        let watch = LauncherWatch::new(&directory, &name, None);

        let failure = watch.reported().unwrap().to_string();

        assert!(
            failure.starts_with("the launcher failed: its report ")
                && failure.contains("cannot be read"),
            "{failure}"
        );
    }
}
