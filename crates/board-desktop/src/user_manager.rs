//! The user manager's environment: the variables the desktop session runs with, which are not
//! those of the board server's own process, and the programs found on its `PATH`.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::Duration;

use crate::process::{self, RunError};

#[derive(Debug, thiserror::Error)]
pub enum UserManagerError {
    /// For the caller to report when it cannot find `systemctl`; [`UserEnvironment::read`]
    /// never returns it.
    #[error("systemctl is not on the board server's PATH")]
    SystemctlMissing,
    #[error("systemctl --user show-environment failed: {stderr}")]
    Failed {
        status: ExitStatus,
        /// What `systemctl` printed on its error output, trimmed.
        stderr: String,
    },
    #[error(
        "systemctl --user show-environment did not answer within {} seconds",
        .0.as_secs_f64()
    )]
    TimedOut(Duration),
    #[error("cannot run systemctl: {0}")]
    Spawn(#[source] io::Error),
}

/// The environment of the user manager (`systemd --user`), in the order of its variable names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserEnvironment {
    variables: BTreeMap<String, OsString>,
}

impl UserEnvironment {
    /// Reads the environment the user manager has right now with `<systemctl> --user
    /// show-environment`.
    ///
    /// `systemctl` runs with the caller's own environment, which is how it reaches the user
    /// manager.
    ///
    /// # Errors
    ///
    /// Returns [`UserManagerError::Spawn`] when `systemctl` cannot be run,
    /// [`UserManagerError::TimedOut`] when it does not finish within `deadline` and
    /// [`UserManagerError::Failed`] when it exits unsuccessfully.
    pub fn read(systemctl: &Path, deadline: Duration) -> Result<Self, UserManagerError> {
        let mut command = Command::new(systemctl);
        command.args(["--user", "show-environment"]);
        let finished = process::run(command, deadline).map_err(|error| match error {
            RunError::TimedOut => UserManagerError::TimedOut(deadline),
            RunError::Spawn(error) | RunError::Io(error) => UserManagerError::Spawn(error),
        })?;
        if !finished.status.success() {
            return Err(UserManagerError::Failed {
                status: finished.status,
                stderr: String::from_utf8_lossy(&finished.stderr).trim().to_owned(),
            });
        }
        Ok(Self::parse(&String::from_utf8_lossy(&finished.stdout)))
    }

    /// Parses the output of `systemctl --user show-environment`: a `NAME=value` per line, where
    /// a value that needs quoting is written `NAME=$'...'` with C escapes.
    ///
    /// A line that is neither is skipped, and logged without its value.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut variables = BTreeMap::new();
        for line in text.lines().filter(|line| !line.is_empty()) {
            let Some((name, value)) = line.split_once('=').filter(|(name, _)| !name.is_empty())
            else {
                tracing::warn!("skipping a line of the user manager's environment without a name");
                continue;
            };
            let value = match value.strip_prefix("$'") {
                None => Some(OsString::from(value)),
                Some(quoted) => quoted
                    .strip_suffix('\'')
                    .and_then(unescape)
                    .map(OsString::from_vec),
            };
            if let Some(value) = value {
                variables.insert(name.to_owned(), value);
            } else {
                tracing::warn!(
                    variable = name,
                    "skipping a variable of the user manager's environment with a malformed value"
                );
            }
        }
        Self { variables }
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&OsStr> {
        self.variables.get(name).map(OsString::as_os_str)
    }

    pub fn variables(&self) -> impl Iterator<Item = (&str, &OsStr)> {
        self.variables
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_os_str()))
    }

    /// Whether a desktop session is reachable: `WAYLAND_DISPLAY` or `DISPLAY` is set.
    #[must_use]
    pub fn has_display(&self) -> bool {
        ["WAYLAND_DISPLAY", "DISPLAY"]
            .into_iter()
            .any(|name| self.get(name).is_some_and(|value| !value.is_empty()))
    }

    /// Finds `program` on this environment's `PATH`, see [`find_program_in`].
    #[must_use]
    pub fn find_program(&self, program: &str) -> Option<PathBuf> {
        find_program_in(self.get("PATH")?, program)
    }
}

/// Finds an executable program.
///
/// A `program` with a `/` in it is a path and is returned when it is an executable regular file.
/// Any other is looked up in the absolute entries of `path`; relative and empty entries are
/// skipped, as the desktop's working directory means nothing to the board.
#[must_use]
pub fn find_program_in(path: &OsStr, program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let program = PathBuf::from(program);
        return is_executable_file(&program).then_some(program);
    }
    if program.is_empty() {
        return None;
    }
    std::env::split_paths(path)
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join(program))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// Decodes the inside of a `$'...'` string into the bytes it stands for.
fn unescape(quoted: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(quoted.len());
    let mut rest = quoted.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        match byte {
            b'\'' => return None,
            b'\\' => {
                let (&escape, tail) = rest.split_first()?;
                let (decoded, after) = match escape {
                    b'x' => number(tail, 16, 2)?,
                    b'0'..=b'7' => number(rest, 8, 3)?,
                    _ => (single_character_escape(escape)?, tail),
                };
                bytes.push(decoded);
                rest = after;
            }
            _ => bytes.push(byte),
        }
    }
    Some(bytes)
}

fn single_character_escape(escape: u8) -> Option<u8> {
    Some(match escape {
        b'\\' | b'\'' | b'"' => escape,
        b'a' => 0x07,
        b'b' => 0x08,
        b'e' => 0x1b,
        b'f' => 0x0c,
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'v' => 0x0b,
        _ => return None,
    })
}

/// Reads one to `max` leading digits of `radix` as a byte, returning it with what follows.
fn number(input: &[u8], radix: u32, max: usize) -> Option<(u8, &[u8])> {
    let length = input
        .iter()
        .take(max)
        .take_while(|digit| char::from(**digit).is_digit(radix))
        .count();
    let (digits, rest) = input.split_at(length);
    let value = u8::from_str_radix(std::str::from_utf8(digits).ok()?, radix).ok()?;
    Some((value, rest))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::time::Instant;

    use tempfile::TempDir;

    use super::*;

    fn value<'a>(environment: &'a UserEnvironment, name: &str) -> &'a [u8] {
        environment.get(name).expect("variable is set").as_bytes()
    }

    fn script(directory: &Path, name: &str, body: &str, mode: u32) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("script is written");
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("mode is set");
        path
    }

    mod parse {
        use super::*;

        #[test]
        fn plain_values_are_read_in_name_order() {
            let environment = UserEnvironment::parse(
                "DISPLAY=:0\nPATH=/usr/bin:/bin\nXDG_RUNTIME_DIR=/run/user/1000\nEMPTY=\n",
            );

            assert_eq!(
                environment.variables().collect::<Vec<_>>(),
                [
                    ("DISPLAY", OsStr::new(":0")),
                    ("EMPTY", OsStr::new("")),
                    ("PATH", OsStr::new("/usr/bin:/bin")),
                    ("XDG_RUNTIME_DIR", OsStr::new("/run/user/1000")),
                ]
            );
        }

        #[test]
        fn a_value_may_contain_an_equals_sign() {
            let environment = UserEnvironment::parse("OPTIONS=a=b=c\nQUOTED=$'x=y'\n");

            assert_eq!(value(&environment, "OPTIONS"), b"a=b=c");
            assert_eq!(value(&environment, "QUOTED"), b"x=y");
        }

        #[test]
        fn every_escape_of_the_quoted_form_is_decoded() {
            let environment = UserEnvironment::parse(
                r#"ESCAPES=$'\\\'\"\a\b\e\f\n\r\t\v'
HEX=$'\x41\x7e\xe2\x82\xac\xff'
OCTAL=$'\101\0\0017\377'
TEXT=$'caf\303\251 and ünï'
"#,
            );

            assert_eq!(
                value(&environment, "ESCAPES"),
                b"\\'\"\x07\x08\x1b\x0c\n\r\t\x0b"
            );
            assert_eq!(value(&environment, "HEX"), b"A~\xe2\x82\xac\xff");
            assert_eq!(value(&environment, "OCTAL"), b"A\0\x017\xff");
            assert_eq!(
                value(&environment, "TEXT"),
                "café and ünï".as_bytes(),
                "an octal escape and plain text may spell the same characters"
            );
        }

        #[test]
        fn a_value_that_is_not_utf8_is_kept_as_bytes() {
            let environment = UserEnvironment::parse("BYTES=$'\\xff\\xfe'\n");

            assert_eq!(value(&environment, "BYTES"), b"\xff\xfe");
        }

        #[test]
        fn malformed_lines_are_skipped_and_the_others_kept() {
            let environment = UserEnvironment::parse(
                "BEFORE=1\n\
                 no equals sign\n\
                 =nameless\n\
                 UNTERMINATED=$'abc\n\
                 BAD_ESCAPE=$'\\q'\n\
                 SHORT_HEX=$'\\xg'\n\
                 BIG_OCTAL=$'\\777'\n\
                 DANGLING=$'abc\\'\n\
                 RAW_QUOTE=$'it's'\n\
                 AFTER=2\n",
            );

            assert_eq!(
                environment.variables().collect::<Vec<_>>(),
                [("AFTER", OsStr::new("2")), ("BEFORE", OsStr::new("1"))]
            );
        }

        #[test]
        fn a_later_line_replaces_an_earlier_one_of_the_same_name() {
            let environment = UserEnvironment::parse("NAME=first\nNAME=second\n");

            assert_eq!(value(&environment, "NAME"), b"second");
        }

        #[test]
        fn nothing_is_an_empty_environment() {
            assert_eq!(UserEnvironment::parse(""), UserEnvironment::default());
        }
    }

    mod queries {
        use super::*;

        #[test]
        fn a_display_is_wayland_or_x11() {
            assert!(UserEnvironment::parse("WAYLAND_DISPLAY=wayland-1\n").has_display());
            assert!(UserEnvironment::parse("DISPLAY=:0\n").has_display());
            assert!(!UserEnvironment::parse("PATH=/bin\n").has_display());
            assert!(!UserEnvironment::parse("WAYLAND_DISPLAY=\nDISPLAY=\n").has_display());
        }

        #[test]
        fn a_program_is_found_on_the_environments_own_path() {
            let directory = TempDir::new().expect("temporary directory");
            let tool = script(directory.path(), "tool", "true", 0o755);
            let environment =
                UserEnvironment::parse(&format!("PATH={}\n", directory.path().display()));

            assert_eq!(environment.find_program("tool"), Some(tool));
            assert_eq!(environment.find_program("other"), None);
        }

        #[test]
        fn without_a_path_no_program_is_found() {
            assert_eq!(UserEnvironment::default().find_program("sh"), None);
        }
    }

    mod read {
        use super::*;

        const DEADLINE: Duration = Duration::from_secs(10);

        #[test]
        fn the_environment_is_what_systemctl_prints_for_the_user_manager() {
            let directory = TempDir::new().expect("temporary directory");
            // `printf`, because dash's `echo` would turn the `\n` into a newline.
            let systemctl = script(
                directory.path(),
                "systemctl",
                r#"[ "$*" = "--user show-environment" ] || exit 2
printf '%s\n' "WAYLAND_DISPLAY=wayland-1" "WORD=\$'a\\nb'""#,
                0o755,
            );

            let environment = UserEnvironment::read(&systemctl, DEADLINE).expect("environment");

            assert!(environment.has_display());
            assert_eq!(value(&environment, "WORD"), b"a\nb");
        }

        #[test]
        fn systemctl_runs_with_the_callers_environment() {
            let directory = TempDir::new().expect("temporary directory");
            let systemctl = script(
                directory.path(),
                "systemctl",
                r#"echo "SEEN_HOME=$HOME""#,
                0o755,
            );

            let environment = UserEnvironment::read(&systemctl, DEADLINE).expect("environment");

            let home = std::env::var_os("HOME").unwrap_or_default();
            assert_eq!(environment.get("SEEN_HOME"), Some(home.as_os_str()));
        }

        #[test]
        fn a_failure_carries_the_trimmed_error_output() {
            let directory = TempDir::new().expect("temporary directory");
            let systemctl = script(
                directory.path(),
                "systemctl",
                "echo 'Failed to connect to bus: No medium found' >&2\necho >&2\nexit 1",
                0o755,
            );

            let error = UserEnvironment::read(&systemctl, DEADLINE).expect_err("systemctl fails");

            assert!(matches!(
                &error,
                UserManagerError::Failed { status, stderr }
                    if status.code() == Some(1)
                        && stderr == "Failed to connect to bus: No medium found"
            ));
            assert_eq!(
                error.to_string(),
                "systemctl --user show-environment failed: Failed to connect to bus: No medium found"
            );
        }

        #[test]
        fn a_hanging_systemctl_is_given_up_on() {
            let directory = TempDir::new().expect("temporary directory");
            let systemctl = script(directory.path(), "systemctl", "sleep 5", 0o755);
            let started = Instant::now();

            let error = UserEnvironment::read(&systemctl, Duration::from_millis(100))
                .expect_err("systemctl hangs");

            assert!(matches!(error, UserManagerError::TimedOut(_)));
            assert_eq!(
                error.to_string(),
                "systemctl --user show-environment did not answer within 0.1 seconds"
            );
            assert!(started.elapsed() < Duration::from_secs(2));
        }

        #[test]
        fn a_systemctl_that_cannot_be_run_is_a_spawn_error() {
            let directory = TempDir::new().expect("temporary directory");

            let error = UserEnvironment::read(&directory.path().join("missing"), DEADLINE)
                .expect_err("nothing to run");

            assert!(matches!(error, UserManagerError::Spawn(_)));
            assert!(error.to_string().starts_with("cannot run systemctl: "));
        }

        #[test]
        fn the_missing_systemctl_message_is_the_callers_to_use() {
            assert_eq!(
                UserManagerError::SystemctlMissing.to_string(),
                "systemctl is not on the board server's PATH"
            );
        }
    }

    mod find_program {
        use super::*;

        #[test]
        fn the_first_entry_holding_the_program_wins() {
            let first = TempDir::new().expect("temporary directory");
            let second = TempDir::new().expect("temporary directory");
            let found = script(first.path(), "tool", "true", 0o755);
            script(second.path(), "tool", "true", 0o755);
            let path = std::env::join_paths([first.path(), second.path()]).expect("path");

            assert_eq!(find_program_in(&path, "tool"), Some(found));
        }

        #[test]
        fn a_file_that_is_not_executable_is_passed_over() {
            let first = TempDir::new().expect("temporary directory");
            let second = TempDir::new().expect("temporary directory");
            script(first.path(), "tool", "true", 0o644);
            let found = script(second.path(), "tool", "true", 0o700);
            let path = std::env::join_paths([first.path(), second.path()]).expect("path");

            assert_eq!(find_program_in(&path, "tool"), Some(found));
            assert_eq!(find_program_in(first.path().as_os_str(), "tool"), None);
        }

        #[test]
        fn a_directory_of_that_name_is_not_a_program() {
            let directory = TempDir::new().expect("temporary directory");
            fs::create_dir(directory.path().join("tool")).expect("directory");

            assert_eq!(find_program_in(directory.path().as_os_str(), "tool"), None);
        }

        #[test]
        fn relative_and_empty_entries_are_skipped() {
            let directory = TempDir::new().expect("temporary directory");
            script(directory.path(), "tool", "true", 0o755);
            // Reaches the directory from the working directory, so that it would hold the program
            // were relative entries not skipped.
            let working = std::env::current_dir().expect("working directory");
            let relative: PathBuf = working
                .ancestors()
                .skip(1)
                .map(|_| "..")
                .chain(
                    directory
                        .path()
                        .components()
                        .skip(1)
                        .map(|c| c.as_os_str().to_str().expect("UTF-8")),
                )
                .collect();
            assert!(relative.join("tool").is_file());
            let path = std::env::join_paths([PathBuf::from(""), PathBuf::from("."), relative])
                .expect("path");

            assert_eq!(find_program_in(&path, "tool"), None);
        }

        #[test]
        fn a_program_with_a_slash_is_a_path() {
            let directory = TempDir::new().expect("temporary directory");
            let tool = script(directory.path(), "tool", "true", 0o755);
            let plain = script(directory.path(), "plain", "true", 0o644);
            let unrelated = TempDir::new().expect("temporary directory");

            let path = unrelated.path().as_os_str();
            assert_eq!(
                find_program_in(path, tool.to_str().expect("UTF-8")),
                Some(tool)
            );
            assert_eq!(find_program_in(path, plain.to_str().expect("UTF-8")), None);
            assert_eq!(
                find_program_in(path, directory.path().to_str().expect("UTF-8")),
                None
            );
            assert_eq!(find_program_in(path, "/nonexistent/tool"), None);
        }

        #[test]
        fn an_empty_name_finds_nothing() {
            let directory = TempDir::new().expect("temporary directory");

            assert_eq!(find_program_in(directory.path().as_os_str(), ""), None);
        }
    }
}
