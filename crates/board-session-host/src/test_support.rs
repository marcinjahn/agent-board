//! A fake session host for the client commands' tests: it listens on a control socket in a
//! temporary directory and speaks the protocol from a thread of its own, so that the synchronous
//! commands can run their own runtime against it.

use std::future::Future;
use std::os::unix::net::UnixListener as StdUnixListener;
use std::thread::{self, JoinHandle};

use rustix::termios::Termios;
use tokio::net::{UnixListener, UnixStream};
use tokio::runtime::Builder;

use crate::Size;
use crate::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation, ViewerInfo, ViewerKind,
};
use crate::secret::SecretDigest;
use crate::socket_dir::{RUNTIME_DIR_VARIABLE, SessionName, SocketDirectory};

pub struct Fixture {
    _runtime_dir: tempfile::TempDir,
    pub dir: SocketDirectory,
}

impl Fixture {
    pub fn new() -> Self {
        let runtime_dir = tempfile::tempdir().unwrap();
        // Tests remove files from this directory, so it must be a temporary one.
        assert!(
            runtime_dir
                .path()
                .canonicalize()
                .unwrap()
                .starts_with(std::env::temp_dir().canonicalize().unwrap())
        );
        let root = runtime_dir.path().as_os_str().to_owned();
        let dir = SocketDirectory::from_lookup(
            |variable| (variable == RUNTIME_DIR_VARIABLE).then(|| root.clone()),
            None,
        )
        .unwrap();
        dir.ensure().unwrap();
        Self {
            _runtime_dir: runtime_dir,
            dir,
        }
    }

    /// Binds the control socket of session `name`.
    pub fn bind(&self, name: &SessionName) -> StdUnixListener {
        StdUnixListener::bind(self.dir.socket_path(name)).unwrap()
    }

    /// Leaves the control socket file of session `name` behind with nothing listening on it.
    pub fn leave_socket(&self, name: &SessionName) {
        drop(self.bind(name));
    }

    /// Stands in for the session host of session `name`: holds its name, answers one connection
    /// with `info`, then runs `until` and goes as a session host does, removing its socket and
    /// giving up its name. Joining the handle returns what `until` returned.
    pub fn serve_session<T: Send + 'static>(
        &self,
        name: &SessionName,
        info: SessionInfo,
        until: impl FnOnce() -> T + Send + 'static,
    ) -> JoinHandle<T> {
        let claim = self.dir.claim(name).unwrap();
        let listener = self.bind(name);
        let socket = self.dir.socket_path(name);
        thread::spawn(move || {
            Self::serve(listener, session_host_hello(), |stream| {
                send_info(stream, info)
            })
            .join()
            .unwrap();
            let outcome = until();
            std::fs::remove_file(socket).unwrap();
            claim.release().unwrap();
            outcome
        })
    }

    /// Serves one connection on `listener`: answers the handshake with `hello`, then hands the
    /// stream to `script`. Joining the handle surfaces a panic of the script.
    pub fn serve<Script, Done>(
        listener: StdUnixListener,
        hello: Hello,
        script: Script,
    ) -> JoinHandle<()>
    where
        Script: FnOnce(UnixStream) -> Done + Send + 'static,
        Done: Future<Output = ()>,
    {
        listener.set_nonblocking(true).unwrap();
        thread::spawn(move || {
            let runtime = Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async move {
                let listener = UnixListener::from_std(listener).unwrap();
                let (mut stream, _) = listener.accept().await.unwrap();
                if protocol::accept(&mut stream, &hello).await.is_ok() {
                    script(stream).await;
                }
            });
        })
    }
}

pub fn name(name: &str) -> SessionName {
    name.parse().unwrap()
}

pub fn session_host_hello() -> Hello {
    Hello::new(Role::SessionHost)
}

pub fn session_info(name: &SessionName) -> SessionInfo {
    SessionInfo {
        name: name.to_string(),
        kind: SessionKind::Claude,
        location: SessionLocation::Cage,
        directory: "/home/user/code/api".to_owned(),
        program_pid: 4242,
        session_host_pids: vec![4240, 4100, 4099, 1],
        size: Size {
            cols: 113,
            rows: 53,
        },
        viewers: vec![ViewerInfo {
            id: 0,
            kind: ViewerKind::Desktop,
            launching: true,
        }],
        size_owner: Some(0),
        takes_deliveries: false,
        resumed_start: None,
    }
}

/// A script for a session host that sends the session information and nothing else.
pub async fn send_info(mut stream: UnixStream, info: SessionInfo) {
    protocol::write_message(&mut stream, &Message::SessionInfo(info))
        .await
        .unwrap();
}

/// A script for a session host that sends the digest of its session key and nothing else.
pub async fn send_key_digest(mut stream: UnixStream, digest: SecretDigest) {
    protocol::write_message(&mut stream, &Message::SessionKey { digest })
        .await
        .unwrap();
}

/// Whether two terminal settings are the same in every field.
pub fn same_settings(a: &Termios, b: &Termios) -> bool {
    a.input_modes == b.input_modes
        && a.output_modes == b.output_modes
        && a.control_modes == b.control_modes
        && a.local_modes == b.local_modes
        && a.line_discipline == b.line_discipline
        && format!("{:?}", a.special_codes) == format!("{:?}", b.special_codes)
        && a.input_speed() == b.input_speed()
        && a.output_speed() == b.output_speed()
}
