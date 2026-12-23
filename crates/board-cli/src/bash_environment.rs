//! The file Claude Code reads before each Bash command of a session, which a `SessionStart` hook
//! adds to.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::Path;

use board_desktop::terminal::shell_quote;

/// Adds `directory` to the end of `PATH`, unless it is there, and `variables` to the environment
/// of the session's Bash commands, by appending to `file`. Other hooks append to it too, and the
/// same lines may be appended more than once in the life of a session, which changes nothing.
///
/// # Errors
///
/// Fails, with nothing written, when `directory` or a value cannot be written as text or
/// `directory` cannot be on a `PATH`, and when the file cannot be opened or written.
pub(crate) fn append(
    file: &Path,
    directory: &Path,
    variables: &[(&str, impl AsRef<OsStr>)],
) -> io::Result<()> {
    let lines = lines(directory, variables)?;
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(file)?
        .write_all(lines.as_bytes())
}

/// The lines [`append`] adds, in plain `sh`. They begin with a line break, because what another
/// hook wrote may end without one.
fn lines(directory: &Path, variables: &[(&str, impl AsRef<OsStr>)]) -> io::Result<String> {
    let directory = text(directory.as_os_str())?;
    if directory.contains(':') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a directory with a colon cannot be on a PATH",
        ));
    }
    let directory = shell_quote(directory);
    let mut lines = format!(
        "\ncase \":${{PATH}}:\" in *:{directory}:*) ;; \
         *) export PATH=\"${{PATH:+${{PATH}}:}}\"{directory} ;; esac\n"
    );
    for (name, value) in variables {
        let value = shell_quote(text(value.as_ref())?);
        // Writing to a string never fails.
        let _ = writeln!(lines, "export {name}={value}");
    }
    Ok(lines)
}

fn text(value: &OsStr) -> io::Result<&str> {
    value
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not valid UTF-8"))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::ffi::OsStringExt;
    use std::process::Command;

    use super::*;

    const NO_VARIABLES: [(&str, &str); 0] = [];
    const AWKWARD: &str = r#"it's "a" $HOME `id` \ dir"#;

    /// The shells found here, of those a session's Bash commands may run in.
    fn shells() -> Vec<&'static str> {
        ["sh", "bash", "zsh", "dash"]
            .into_iter()
            .filter(|shell| {
                let found = Command::new(shell).args(["-c", ":"]).status();
                found.is_ok_and(|status| status.success())
            })
            .collect()
    }

    /// `PATH` and `VALUE` in `shell` once it has read `file` with `path` for its `PATH`.
    fn read_by(shell: &str, file: &Path, path: &str) -> (String, String) {
        let program = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|directory| directory.join(shell))
            .find(|program| program.is_file())
            .unwrap();
        let output = Command::new(program)
            .args(["-c", r#". "$0" && printf '%s\n%s' "$PATH" "$VALUE""#])
            .arg(file)
            .env_clear()
            .env("PATH", path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{shell}: {output:?}");
        assert!(output.stderr.is_empty(), "{shell}: {output:?}");
        let printed = String::from_utf8(output.stdout).unwrap();
        let (path, value) = printed.split_once('\n').unwrap();
        (path.to_owned(), value.to_owned())
    }

    #[test]
    fn every_shell_gets_the_directory_last_and_the_value_however_often_the_lines_are_there() {
        let shells = shells();
        assert!(shells.contains(&"sh"));
        for directory in ["/opt/board/bin", &format!("/opt/{AWKWARD}/bin")] {
            let scratch = tempfile::tempdir().unwrap();
            let file = scratch.path().join("environment");
            for times in 1..=2 {
                append(&file, Path::new(directory), &[("VALUE", AWKWARD)]).unwrap();
                for shell in &shells {
                    assert_eq!(
                        read_by(shell, &file, "/usr/bin:/bin"),
                        (format!("/usr/bin:/bin:{directory}"), AWKWARD.to_owned()),
                        "{shell}, {times} times"
                    );
                }
            }
        }
    }

    #[test]
    fn a_path_that_has_the_directory_stays_as_it_is() {
        let scratch = tempfile::tempdir().unwrap();
        let file = scratch.path().join("environment");
        append(&file, Path::new("/opt/b*/bin"), &NO_VARIABLES).unwrap();

        for shell in shells() {
            for path in [
                "/opt/b*/bin",
                "/opt/b*/bin:/usr/bin",
                "/usr/bin:/opt/b*/bin:/bin",
                "/usr/bin:/opt/b*/bin",
            ] {
                assert_eq!(read_by(shell, &file, path).0, path, "{shell}");
            }
            for path in ["/opt/board/bin", "/opt/b*/bin/more"] {
                assert_eq!(
                    read_by(shell, &file, path).0,
                    format!("{path}:/opt/b*/bin"),
                    "{shell}"
                );
            }
            assert_eq!(read_by(shell, &file, "").0, "/opt/b*/bin", "{shell}");
        }
    }

    #[test]
    fn what_is_in_the_file_is_kept() {
        for before in ["export VALUE=theirs\n", "export VALUE=theirs"] {
            let scratch = tempfile::tempdir().unwrap();
            let file = scratch.path().join("environment");
            fs::write(&file, before).unwrap();

            append(&file, Path::new("/opt/board/bin"), &NO_VARIABLES).unwrap();

            assert!(fs::read_to_string(&file).unwrap().starts_with(before));
            assert_eq!(
                read_by("sh", &file, "/bin"),
                ("/bin:/opt/board/bin".to_owned(), "theirs".to_owned())
            );
        }
    }

    #[test]
    fn what_no_shell_line_can_say_is_refused_with_nothing_written() {
        let scratch = tempfile::tempdir().unwrap();
        let file = scratch.path().join("environment");
        let not_text = OsString::from_vec(vec![b'/', 0xff]);

        for result in [
            append(&file, Path::new("/opt/a:b/bin"), &NO_VARIABLES),
            append(&file, Path::new(&not_text), &NO_VARIABLES),
            append(&file, Path::new("/opt/bin"), &[("VALUE", &not_text)]),
        ] {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
        assert!(!file.exists());
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_an_error() {
        let scratch = tempfile::tempdir().unwrap();

        for file in [scratch.path(), &scratch.path().join("missing/environment")] {
            assert!(append(file, Path::new("/opt/bin"), &NO_VARIABLES).is_err());
        }
    }
}
