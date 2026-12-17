//! Where control sockets live, and session names.

use std::ffi::OsString;
use std::fmt;
use std::fs::{DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use tokio::net::UnixStream;

/// Overrides `XDG_RUNTIME_DIR` as the directory that holds the control sockets' directory.
pub const RUNTIME_DIR_VARIABLE: &str = "SESSION_BOARD_RUNTIME_DIR";
const XDG_RUNTIME_DIR_VARIABLE: &str = "XDG_RUNTIME_DIR";
const SOCKETS_SUBDIRECTORY: &str = "session-board";
const SOCKET_EXTENSION: &str = "sock";
const DIRECTORY_MODE: u32 = 0o700;

/// The directory that holds the control sockets, private to the user.
#[derive(Debug, Clone)]
pub struct SocketDirectory {
    path: PathBuf,
}

impl SocketDirectory {
    /// Places the directory through `lookup`, which returns the value of a variable if it is set.
    /// `SESSION_BOARD_RUNTIME_DIR` wins over `XDG_RUNTIME_DIR`; an empty value counts as unset.
    ///
    /// # Errors
    ///
    /// Returns [`SocketDirectoryError`] when neither variable is set.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, SocketDirectoryError> {
        let lookup = |name: &str| lookup(name).filter(|value| !value.is_empty());

        let runtime = lookup(RUNTIME_DIR_VARIABLE)
            .or_else(|| lookup(XDG_RUNTIME_DIR_VARIABLE))
            .ok_or(SocketDirectoryError::NoRuntimeDirectory)?;
        Ok(Self {
            path: PathBuf::from(runtime).join(SOCKETS_SUBDIRECTORY),
        })
    }

    /// `<runtime>/session-board`.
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

    /// Connects to the control socket of session `name`.
    pub(crate) async fn connect(&self, name: &SessionName) -> Result<UnixStream, ConnectFailure> {
        Ok(UnixStream::connect(self.socket_path(name)).await?)
    }
}

/// Why a control socket could not be connected to.
#[derive(Debug)]
pub(crate) enum ConnectFailure {
    /// The socket file is missing.
    NoSuchSession,
    /// The socket file is there but nothing listens on it, as after its session host died.
    NotAnswering,
    Other(io::Error),
}

impl From<io::Error> for ConnectFailure {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::NoSuchSession,
            io::ErrorKind::ConnectionRefused => Self::NotAnswering,
            _ => Self::Other(error),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SocketDirectoryError {
    #[error("$XDG_RUNTIME_DIR is not set")]
    NoRuntimeDirectory,
}

/// The name of a controllable session, safe to use as a file name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ]);

        let directory = SocketDirectory::from_lookup(lookup).unwrap();

        assert_eq!(directory.path(), Path::new("/tmp/board/session-board"));
    }

    #[test]
    fn the_xdg_runtime_directory_is_the_fallback() {
        let lookup = lookup_in(&[("XDG_RUNTIME_DIR", "/run/user/1000")]);

        let directory = SocketDirectory::from_lookup(lookup).unwrap();

        assert_eq!(directory.path(), Path::new("/run/user/1000/session-board"));
    }

    #[test]
    fn an_empty_board_variable_falls_back_to_the_xdg_runtime_directory() {
        let lookup = lookup_in(&[
            (RUNTIME_DIR_VARIABLE, ""),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ]);

        let directory = SocketDirectory::from_lookup(lookup).unwrap();

        assert_eq!(directory.path(), Path::new("/run/user/1000/session-board"));
    }

    #[test]
    fn empty_and_absent_variables_mean_there_is_no_runtime_directory() {
        let absent = SocketDirectory::from_lookup(lookup_in(&[]));
        let empty = SocketDirectory::from_lookup(lookup_in(&[
            (RUNTIME_DIR_VARIABLE, ""),
            ("XDG_RUNTIME_DIR", ""),
        ]));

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
        let directory = SocketDirectory::from_lookup(lookup).unwrap();
        let name: SessionName = "work-1".parse().unwrap();

        let path = directory.socket_path(&name);

        assert_eq!(path, Path::new("/tmp/board/session-board/work-1.sock"));
    }

    #[test]
    fn ensure_creates_the_directory_with_mode_0700() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join(SOCKETS_SUBDIRECTORY),
        };

        directory.ensure().unwrap();

        assert_eq!(mode_of(directory.path()), 0o700);
    }

    #[test]
    fn ensure_fixes_the_mode_of_an_existing_directory() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join(SOCKETS_SUBDIRECTORY),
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
            path: runtime.path().join("missing").join(SOCKETS_SUBDIRECTORY),
        };

        let result = directory.ensure();

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn ensure_refuses_a_path_that_is_not_a_directory() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory {
            path: runtime.path().join(SOCKETS_SUBDIRECTORY),
        };
        std::fs::write(directory.path(), b"").unwrap();

        let result = directory.ensure();

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotADirectory);
    }

    #[test]
    fn a_missing_socket_is_a_missing_session_and_a_refused_connection_is_no_answer() {
        let missing = ConnectFailure::from(io::Error::from(io::ErrorKind::NotFound));
        let refused = ConnectFailure::from(io::Error::from(io::ErrorKind::ConnectionRefused));
        let other = ConnectFailure::from(io::Error::from(io::ErrorKind::PermissionDenied));

        assert!(matches!(missing, ConnectFailure::NoSuchSession));
        assert!(matches!(refused, ConnectFailure::NotAnswering));
        assert!(
            matches!(other, ConnectFailure::Other(error) if error.kind() == io::ErrorKind::PermissionDenied)
        );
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
