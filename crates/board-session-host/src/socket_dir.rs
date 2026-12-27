//! Where control sockets live, and session names.

use std::ffi::OsString;
use std::fmt;
use std::fs::{DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use board_core::config::control_socket_directory;
use tokio::net::UnixStream;

mod claim;
mod files;
mod naming;

pub use board_core::config::RUNTIME_DIR_VARIABLE;
pub(crate) use claim::CLAIM_PATIENCE;
pub use claim::{ClaimError, NameClaim};
pub use files::{HostFile, HostFileKind};
pub use naming::SessionNaming;

const SOCKET_EXTENSION: &str = "sock";
const LOCK_EXTENSION: &str = "lock";
const ERROR_EXTENSION: &str = "error";
const RECORD_EXTENSION: &str = "record";
const OWNERS_CHANNEL_EXTENSION: &str = "channel";
const DIRECTORY_MODE: u32 = 0o700;

/// The directory that holds the control sockets, private to the user.
#[derive(Debug, Clone)]
pub struct SocketDirectory {
    path: PathBuf,
}

impl SocketDirectory {
    /// Places the directory through `lookup`, which returns the value of a variable if it is set.
    /// `AGENT_BOARD_RUNTIME_DIR` wins over `XDG_RUNTIME_DIR`; an empty value counts as unset. `home`
    /// is the user's home directory, if known, whose install names the directory.
    ///
    /// # Errors
    ///
    /// Returns [`SocketDirectoryError`] when neither variable is set.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<OsString>,
        home: Option<&Path>,
    ) -> Result<Self, SocketDirectoryError> {
        control_socket_directory(lookup, home)
            .map(Self::new)
            .ok_or(SocketDirectoryError::NoRuntimeDirectory)
    }

    /// A directory already placed, for example from the board's configuration.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// The directory itself, in the runtime directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Creates the directory with mode `0700` if it is missing, and sets that mode if it is
    /// present. The runtime directory holding it is not created.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the runtime directory is missing, when the path exists but is
    /// not a directory, or when the directory cannot be created or its mode set.
    pub fn ensure(&self) -> io::Result<()> {
        match DirBuilder::new().mode(DIRECTORY_MODE).create(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        if !std::fs::metadata(&self.path)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                format!("{} is not a directory", self.path.display()),
            ));
        }
        // The creation mode is cut by the umask, and an existing directory keeps its own.
        std::fs::set_permissions(&self.path, Permissions::from_mode(DIRECTORY_MODE))
    }

    /// `<path>/<name>.sock`.
    #[must_use]
    pub fn socket_path(&self, name: &SessionName) -> PathBuf {
        self.path.join(format!("{name}.{SOCKET_EXTENSION}"))
    }

    /// `<path>/<name>.lock`, the file whose lock claims the name.
    #[must_use]
    pub fn lock_path(&self, name: &SessionName) -> PathBuf {
        self.path.join(format!("{name}.{LOCK_EXTENSION}"))
    }

    /// `<path>/<name>.error`, where a launcher that failed leaves its error.
    #[must_use]
    pub fn error_path(&self, name: &SessionName) -> PathBuf {
        self.path.join(format!("{name}.{ERROR_EXTENSION}"))
    }

    /// `<path>/<name>.record`, what a session host notes of a shell.
    #[must_use]
    pub fn record_path(&self, name: &SessionName) -> PathBuf {
        self.path.join(format!("{name}.{RECORD_EXTENSION}"))
    }

    /// `<path>/owner-<port>.channel`, the socket of the owner's channel of the board on `port`.
    #[must_use]
    pub fn owners_channel_path(&self, port: u16) -> PathBuf {
        self.path
            .join(format!("owner-{port}.{OWNERS_CHANNEL_EXTENSION}"))
    }

    /// The names of the sessions that have a control socket, sorted. Entries that are not
    /// `<valid name>.sock` are skipped, a socket nothing owns included: telling those apart is
    /// [`Self::remove_if_leftover`]'s business. A missing directory holds no sessions.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the directory cannot be read.
    pub fn sessions(&self) -> io::Result<Vec<SessionName>> {
        let mut sessions: Vec<_> = self
            .named_entries()?
            .into_iter()
            .filter(|(_, kind, _)| *kind == HostFileKind::Socket)
            .map(|(name, ..)| name)
            .collect();
        sessions.sort();
        Ok(sessions)
    }

    /// Connects to the control socket of session `name`.
    pub(crate) async fn connect(&self, name: &SessionName) -> io::Result<UnixStream> {
        UnixStream::connect(self.socket_path(name)).await
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SocketDirectoryError {
    #[error("$XDG_RUNTIME_DIR is not set")]
    NoRuntimeDirectory,
}

/// The name of a controllable session, safe to use as a file name.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub struct SessionName(String);

const MAX_NAME_LENGTH: usize = 64;

impl SessionName {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for SessionName {
    type Err = InvalidSessionName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        if name.is_empty() {
            return Err(InvalidSessionName::Empty);
        }
        if name.len() > MAX_NAME_LENGTH {
            return Err(InvalidSessionName::TooLong);
        }
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(InvalidSessionName::InvalidCharacter);
        }
        if name.starts_with(['.', '-']) {
            return Err(InvalidSessionName::InvalidStart);
        }
        Ok(Self(name.to_owned()))
    }
}

impl TryFrom<String> for SessionName {
    type Error = InvalidSessionName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

impl From<SessionName> for String {
    fn from(name: SessionName) -> Self {
        name.0
    }
}

impl fmt::Display for SessionName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidSessionName {
    #[error("a session name cannot be empty")]
    Empty,
    #[error("a session name may be at most 64 bytes long")]
    TooLong,
    #[error("a session name may only hold letters, digits, '.', '_' and '-'")]
    InvalidCharacter,
    #[error("a session name cannot start with '.' or '-'")]
    InvalidStart,
}

#[cfg(test)]
mod tests {
    use board_core::config::{BOARD_NAME, XDG_RUNTIME_DIR_VARIABLE};

    use super::*;

    fn lookup_in<'a>(
        variables: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            variables
                .iter()
                .find(|(variable, _)| *variable == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    fn mode_of(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn the_board_variable_wins_over_the_xdg_runtime_directory() {
        let lookup = lookup_in(&[
            (RUNTIME_DIR_VARIABLE, "/tmp/board"),
            (XDG_RUNTIME_DIR_VARIABLE, "/run/user/1000"),
        ]);

        let directory = SocketDirectory::from_lookup(lookup, None).unwrap();

        assert_eq!(directory.path(), Path::new("/tmp/board/agent-board"));
    }

    #[test]
    fn the_xdg_runtime_directory_is_the_fallback() {
        let lookup = lookup_in(&[(XDG_RUNTIME_DIR_VARIABLE, "/run/user/1000")]);

        let directory = SocketDirectory::from_lookup(lookup, None).unwrap();

        assert_eq!(directory.path(), Path::new("/run/user/1000/agent-board"));
    }

    #[test]
    fn an_old_install_keeps_its_directory_name() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".claude/session-board")).unwrap();

        for variable in [RUNTIME_DIR_VARIABLE, XDG_RUNTIME_DIR_VARIABLE] {
            let variables = [(variable, "/run/user/1000")];
            let directory =
                SocketDirectory::from_lookup(lookup_in(&variables), Some(home.path())).unwrap();

            assert_eq!(directory.path(), Path::new("/run/user/1000/session-board"));
        }
    }

    #[test]
    fn an_empty_board_variable_falls_back_to_the_xdg_runtime_directory() {
        let lookup = lookup_in(&[
            (RUNTIME_DIR_VARIABLE, ""),
            (XDG_RUNTIME_DIR_VARIABLE, "/run/user/1000"),
        ]);

        let directory = SocketDirectory::from_lookup(lookup, None).unwrap();

        assert_eq!(directory.path(), Path::new("/run/user/1000/agent-board"));
    }

    #[test]
    fn empty_and_absent_variables_mean_there_is_no_runtime_directory() {
        let absent = SocketDirectory::from_lookup(lookup_in(&[]), None);
        let empty = SocketDirectory::from_lookup(
            lookup_in(&[(RUNTIME_DIR_VARIABLE, ""), (XDG_RUNTIME_DIR_VARIABLE, "")]),
            None,
        );

        assert!(matches!(
            absent,
            Err(SocketDirectoryError::NoRuntimeDirectory)
        ));
        assert!(matches!(
            empty,
            Err(SocketDirectoryError::NoRuntimeDirectory)
        ));
    }

    #[test]
    fn a_socket_path_is_the_session_name_with_the_sock_extension() {
        let lookup = lookup_in(&[(RUNTIME_DIR_VARIABLE, "/tmp/board")]);
        let directory = SocketDirectory::from_lookup(lookup, None).unwrap();
        let name: SessionName = "work-1".parse().unwrap();

        let path = directory.socket_path(&name);

        assert_eq!(path, Path::new("/tmp/board/agent-board/work-1.sock"));
    }

    #[test]
    fn the_owners_channel_is_no_file_of_a_session() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory::new(runtime.path().join(BOARD_NAME));
        directory.ensure().unwrap();
        let path = directory.owners_channel_path(7000);

        let _channel = std::os::unix::net::UnixListener::bind(&path).unwrap();

        assert_eq!(path, directory.path().join("owner-7000.channel"));
        assert_eq!(directory.sessions().unwrap(), []);
        assert!(directory.files().unwrap().is_empty());
    }

    #[test]
    fn ensure_creates_the_directory_with_mode_0700() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join(BOARD_NAME),
        };

        directory.ensure().unwrap();

        assert_eq!(mode_of(directory.path()), 0o700);
    }

    #[test]
    fn ensure_fixes_the_mode_of_an_existing_directory() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join(BOARD_NAME),
        };
        std::fs::create_dir(directory.path()).unwrap();
        std::fs::set_permissions(directory.path(), Permissions::from_mode(0o755)).unwrap();

        directory.ensure().unwrap();

        assert_eq!(mode_of(directory.path()), 0o700);
    }

    #[test]
    fn ensure_does_not_create_the_runtime_directory() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join("missing").join(BOARD_NAME),
        };

        let result = directory.ensure();

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn ensure_refuses_a_path_that_is_not_a_directory() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join(BOARD_NAME),
        };
        std::fs::write(directory.path(), b"").unwrap();

        let result = directory.ensure();

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotADirectory);
    }

    #[test]
    fn the_paths_of_the_other_files_sit_next_to_the_socket() {
        let lookup = lookup_in(&[(RUNTIME_DIR_VARIABLE, "/tmp/board")]);
        let directory = SocketDirectory::from_lookup(lookup, None).unwrap();
        let name: SessionName = "work-1".parse().unwrap();

        assert_eq!(
            directory.lock_path(&name),
            Path::new("/tmp/board/agent-board/work-1.lock")
        );
        assert_eq!(
            directory.error_path(&name),
            Path::new("/tmp/board/agent-board/work-1.error")
        );
        assert_eq!(
            directory.record_path(&name),
            Path::new("/tmp/board/agent-board/work-1.record")
        );
    }

    #[test]
    fn the_sessions_are_the_valid_names_of_the_socket_entries_sorted() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().to_owned(),
        };
        let files = [
            "b.sock",
            "a.sock",
            "B.sock",
            "a.lock",
            "a.error",
            "c.lock",
            "c.record",
            ".d.sock",
            ".a.error.123",
            "-e.sock",
            "two words.sock",
            ".sock",
            "sock",
            "f.sock.bak",
            "g.SOCK",
            "h.sock",
        ];
        for file in files {
            std::fs::write(runtime.path().join(file), b"").unwrap();
        }

        let sessions = directory.sessions().unwrap();

        let names: Vec<_> = sessions.iter().map(SessionName::as_str).collect();
        assert_eq!(names, ["B", "a", "b", "h"]);
    }

    #[test]
    fn a_missing_directory_has_no_sessions() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join("missing"),
        };

        assert_eq!(directory.sessions().unwrap(), Vec::new());
    }

    #[test]
    fn a_session_name_is_written_and_read_as_text_and_checked_on_reading() {
        let name: SessionName = "work-1".parse().unwrap();

        let json = serde_json::to_string(&name).unwrap();
        let back: SessionName = serde_json::from_str(&json).unwrap();

        assert_eq!(json, "\"work-1\"");
        assert_eq!(back, name);
        assert!(serde_json::from_str::<SessionName>("\"../x\"").is_err());
    }

    #[test]
    fn valid_session_names_are_accepted() {
        let longest = "a".repeat(64);
        let names = [
            "a",
            "work",
            "Work_1",
            "a.b-c_d",
            "1",
            "x.",
            "x-",
            "_leading-underscore",
            longest.as_str(),
        ];

        for name in names {
            let parsed = name.parse::<SessionName>();

            assert_eq!(parsed.unwrap().as_str(), name, "{name:?}");
        }
    }

    #[test]
    fn invalid_session_names_are_refused_with_the_reason() {
        let too_long = "a".repeat(65);
        let cases = [
            ("", InvalidSessionName::Empty),
            (too_long.as_str(), InvalidSessionName::TooLong),
            ("two words", InvalidSessionName::InvalidCharacter),
            ("a/b", InvalidSessionName::InvalidCharacter),
            ("a:b", InvalidSessionName::InvalidCharacter),
            ("zażółć", InvalidSessionName::InvalidCharacter),
            ("a\0b", InvalidSessionName::InvalidCharacter),
            (".hidden", InvalidSessionName::InvalidStart),
            ("..", InvalidSessionName::InvalidStart),
            ("-flag", InvalidSessionName::InvalidStart),
        ];

        for (name, reason) in cases {
            let parsed = name.parse::<SessionName>();

            assert_eq!(parsed.unwrap_err(), reason, "{name:?}");
        }
    }

    #[test]
    fn a_session_name_displays_as_it_was_written() {
        let name: SessionName = "work-1".parse().unwrap();

        assert_eq!(name.to_string(), "work-1");
    }
}
