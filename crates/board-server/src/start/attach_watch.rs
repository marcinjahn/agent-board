//! The terminals that windows the board opens attach to a session that already runs: watching for
//! that of one opening, and finding one that is still attached.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::{env, fs};

use board_core::procfs;
use board_desktop::placement::{SessionWatch, Stopped};
use board_session_host::socket_dir::{SessionName, SocketDirectory};

/// The launcher's command that attaches the terminal it runs in to a session.
pub(super) const ATTACH: &str = "attach";

/// The hidden option of [`ATTACH`] that takes the word of one opening of a window.
pub(super) const OPENING: &str = "--opening";

/// Watches for the viewer that one opening of a window started, which is told from every other
/// viewer of the session by the opening's word.
#[derive(Debug)]
pub(super) struct AttachWatch {
    launcher: PathBuf,
    name: SessionName,
    opening: String,
    /// That of the viewer, once it was found.
    ancestry: Option<Vec<u32>>,
}

impl AttachWatch {
    pub fn new(launcher: &Path, name: &SessionName, opening: String) -> Self {
        Self {
            launcher: launcher.to_owned(),
            name: name.clone(),
            opening,
            ancestry: None,
        }
    }

    /// Whether the viewer runs at this moment, also when it was found before.
    pub fn viewer_runs(&self) -> bool {
        self.find_viewer().is_some()
    }

    fn find_viewer(&self) -> Option<u32> {
        find_process(|_, command_line| {
            is_viewer(command_line, &self.launcher, &self.name, &self.opening)
        })
    }
}

/// Whether a window that this board opened for the running session `name`, by any opening, is still
/// open: whether its viewer runs.
///
/// Another board on the computer may have a session of the same name, so the viewer has to run the
/// binary of this very `launcher` and to use the control sockets in `sockets`, where it shows which
/// it uses.
pub(super) fn has_window(launcher: &Path, sockets: &SocketDirectory, name: &SessionName) -> bool {
    let Some(binary) = binary_of(launcher) else {
        return false;
    };
    find_process(|pid, command_line| {
        is_window_of(command_line, &binary, name)
            && sockets_of(pid).is_none_or(|used| resolved(used.path()) == resolved(sockets.path()))
    })
    .is_some()
}

/// The first process whose id and command line, as `/proc` gives it, `is_it` accepts.
fn find_process(is_it: impl Fn(u32, &[u8]) -> bool) -> Option<u32> {
    let processes = procfs::processes()
        .inspect_err(|error| tracing::debug!("cannot list the processes: {error}"))
        .ok()?;
    processes.into_iter().find(|pid| {
        fs::read(format!("/proc/{pid}/cmdline"))
            .is_ok_and(|command_line| is_it(*pid, &command_line))
    })
}

/// The binary that `launcher`, a script in `bin` of a checkout, replaces itself with, by the path
/// the script gives it.
fn binary_of(launcher: &Path) -> Option<PathBuf> {
    let launcher = resolved(launcher);
    let checkout = launcher.parent()?.parent()?;
    Some(checkout.join(".bin").join(launcher.file_name()?))
}

/// The control-socket directory that the process `pid` finds from its environment, `None` when it
/// does not show one.
fn sockets_of(pid: u32) -> Option<SocketDirectory> {
    let environment = fs::read(format!("/proc/{pid}/environ")).ok()?;
    let lookup = |name: &str| variable(&environment, name);
    let home = lookup("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(env::home_dir);
    SocketDirectory::from_lookup(lookup, home.as_deref()).ok()
}

/// The value of the variable `name` in `environment`, as `/proc` gives it.
fn variable(environment: &[u8], name: &str) -> Option<OsString> {
    environment
        .split(|byte| *byte == 0)
        .find_map(|entry| entry.strip_prefix(name.as_bytes())?.strip_prefix(b"="))
        .map(|value| OsStr::from_bytes(value).to_owned())
}

/// `path` without symbolic links, or as it is when it cannot be resolved.
fn resolved(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

impl SessionWatch for AttachWatch {
    /// That of the viewer, as the session host is not in the window that attaches to it.
    fn window_ancestry(&mut self) -> Result<Option<Vec<u32>>, Stopped> {
        if self.ancestry.is_none() {
            self.ancestry = self
                .find_viewer()
                .map(|viewer| procfs::self_and_ancestors(viewer, procfs::parent));
        }
        Ok(self.ancestry.clone())
    }
}

/// Whether `command_line`, as `/proc` gives it, is that of the launcher's binary attaching to the
/// session `name` for the opening with the word `opening`.
///
/// The launcher is a script that replaces itself with a binary of the same name in another
/// directory, so only the name of the program is compared: the word is of this opening alone.
fn is_viewer(command_line: &[u8], launcher: &Path, name: &SessionName, opening: &str) -> bool {
    viewer_of_an_opening(command_line, name).is_some_and(|viewer| {
        viewer.program.file_name() == launcher.file_name() && viewer.opening == opening.as_bytes()
    })
}

/// Whether `command_line` is that of `binary` attaching to the session `name` for any opening.
///
/// The program is compared as the process was called and not as its `exe` link shows it, which no
/// longer names the path once an update has put another file there.
fn is_window_of(command_line: &[u8], binary: &Path, name: &SessionName) -> bool {
    viewer_of_an_opening(command_line, name).is_some_and(|viewer| viewer.program == binary)
}

/// A command line that attaches to a session for an opening of a window.
struct ViewerWords<'a> {
    program: &'a Path,
    opening: &'a [u8],
}

/// The words of `command_line`, as `/proc` gives it, if it attaches to the session `name` for an
/// opening. A terminal or a shell that is told to run the launcher has more words than these five.
fn viewer_of_an_opening<'a>(command_line: &'a [u8], name: &SessionName) -> Option<ViewerWords<'a>> {
    let words: Vec<&[u8]> = command_line
        .strip_suffix(b"\0")?
        .split(|byte| *byte == 0)
        .collect();
    let [program, command, option, opening, session] = words[..] else {
        return None;
    };
    (command == ATTACH.as_bytes()
        && option == OPENING.as_bytes()
        && session == name.as_str().as_bytes())
    .then(|| ViewerWords {
        program: Path::new(OsStr::from_bytes(program)),
        opening,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};
    use std::{iter, thread};

    use super::*;

    const LAUNCHER: &str = "/checkout/bin/agent-board";
    const BINARY: &str = "/checkout/.bin/agent-board";
    const WORD: &str = "0badc0de";
    /// Before the process id, the name of the file a [`Viewer`]'s script creates.
    const STARTED: &str = "started-";

    type Environment<'a> = &'a [(&'a str, &'a Path)];

    /// A process with the words of a viewer, which ends when it is dropped.
    pub(in super::super) struct Viewer(Child);

    impl Viewer {
        /// A shell called as the launcher's binary is, with `words` after it. The first of them is
        /// [`ATTACH`], which for the shell is a script in its directory that waits for a line.
        pub(in super::super) fn with_words(words: &[&str], directory: &tempfile::TempDir) -> Self {
            Self::running(BINARY, words, &[], directory)
        }

        /// Like [`Self::with_words`], called as `binary` and with no other variables than
        /// `environment`.
        pub(in super::super) fn running(
            binary: &str,
            words: &[&str],
            environment: Environment,
            directory: &tempfile::TempDir,
        ) -> Self {
            let script = format!(": >{STARTED}$$\nread -r line\n");
            fs::write(directory.path().join(ATTACH), script).unwrap();
            let child = Command::new("/bin/sh")
                .arg0(binary)
                .args(words)
                .env_clear()
                .envs(environment.iter().copied())
                .current_dir(directory.path())
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            let viewer = Self(child);
            viewer.wait_until_shown(binary, words, directory.path());
            viewer
        }

        /// Waits until `/proc` shows the process as it was started. `spawn` can return before
        /// that: a look-up then finds no words, part of them or those of this process, and no
        /// variables. The shell then still cuts each variable at its `=` for a moment as it takes
        /// them in, so its script, which runs after that, has to have started too.
        fn wait_until_shown(&self, binary: &str, words: &[&str], directory: &Path) {
            const LIMIT: Duration = Duration::from_secs(10);

            let command_line: Vec<u8> = iter::once(&binary)
                .chain(words)
                .flat_map(|word| word.bytes().chain([0]))
                .collect();
            let script_started = directory.join(format!("{STARTED}{}", self.pid()));
            let is_shown = || {
                script_started.exists()
                    && fs::read(format!("/proc/{}/cmdline", self.pid()))
                        .is_ok_and(|shown| shown == command_line)
            };

            let waiting_since = Instant::now();
            while !is_shown() {
                assert!(
                    waiting_since.elapsed() < LIMIT,
                    "the process started as {binary:?} with {words:?} is not ready after {LIMIT:?}"
                );
                thread::sleep(Duration::from_millis(1));
            }
        }

        /// The one the board's opening with the word `opening` starts.
        fn of_opening(opening: &str, name: &str, directory: &tempfile::TempDir) -> Self {
            Self::with_words(&[ATTACH, OPENING, opening, name], directory)
        }

        fn pid(&self) -> u32 {
            self.0.id()
        }
    }

    impl Drop for Viewer {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A session name no other test and no other run has.
    fn unique_name(word: &str) -> SessionName {
        format!("{word}-{}", std::process::id()).parse().unwrap()
    }

    fn watch(name: &SessionName) -> AttachWatch {
        AttachWatch::new(Path::new(LAUNCHER), name, WORD.to_owned())
    }

    #[test]
    fn only_the_launcher_s_binary_attaching_for_the_opening_is_its_viewer() {
        let own = ["attach", "--opening", WORD, "work"];
        let [attach, option, word, name] = own;
        let table: [(&[&str], bool); 12] = [
            (&[BINARY, attach, option, word, name], true),
            (&[LAUNCHER, attach, option, word, name], true),
            (&[BINARY, attach, option, "0ddba115", name], false),
            (&[BINARY, attach, name], false),
            (&[BINARY, attach, "--other", word, name], false),
            (&["/bin/sh", LAUNCHER, attach, option, word, name], false),
            (&["term", "-e", LAUNCHER, attach, option, word, name], false),
            (&["/checkout/.bin/other", attach, option, word, name], false),
            (&[BINARY, attach, option, word, "work-2"], false),
            (&[BINARY, "launch", option, word, name], false),
            (&[BINARY, attach, option, word], false),
            (&[], false),
        ];

        for (words, is_one) in table {
            let command_line = words.join("\0") + "\0";
            assert_eq!(
                is_viewer(
                    command_line.as_bytes(),
                    Path::new(LAUNCHER),
                    &"work".parse().unwrap(),
                    WORD
                ),
                is_one,
                "{words:?}"
            );
        }
    }

    #[test]
    fn a_window_of_the_session_is_the_whole_path_of_the_binary_attaching_for_any_opening() {
        let own = ["attach", "--opening", WORD, "work"];
        let [attach, option, word, name] = own;
        let table: [(&[&str], bool); 12] = [
            (&[BINARY, attach, option, word, name], true),
            (&[BINARY, attach, option, "0ddba115", name], true),
            (&[BINARY, attach, name], false),
            (&[BINARY, attach, "--other", word, name], false),
            (&[LAUNCHER, attach, option, word, name], false),
            (
                &["/other/.bin/agent-board", attach, option, word, name],
                false,
            ),
            (&["agent-board", attach, option, word, name], false),
            (&["/bin/sh", LAUNCHER, attach, option, word, name], false),
            (&["term", "-e", BINARY, attach, option, word, name], false),
            (&[BINARY, attach, option, word, "work-2"], false),
            (&[BINARY, "launch", option, word, name], false),
            (&[], false),
        ];

        for (words, is_one) in table {
            let command_line = words.join("\0") + "\0";
            assert_eq!(
                is_window_of(
                    command_line.as_bytes(),
                    Path::new(BINARY),
                    &"work".parse().unwrap()
                ),
                is_one,
                "{words:?}"
            );
        }
    }

    #[test]
    fn the_binary_is_the_one_the_launcher_resolves_itself_to() {
        let directory = tempfile::tempdir().unwrap();
        let checkout = directory.path().canonicalize().unwrap().join("checkout");
        fs::create_dir_all(checkout.join("bin")).unwrap();
        fs::write(checkout.join("bin/agent-board"), "").unwrap();
        let by_another_path = directory.path().join("link");
        std::os::unix::fs::symlink(&checkout, &by_another_path).unwrap();

        assert_eq!(
            binary_of(&by_another_path.join("bin/agent-board")),
            Some(checkout.join(".bin/agent-board"))
        );
        assert_eq!(
            binary_of(Path::new(LAUNCHER)).as_deref(),
            Some(Path::new(BINARY))
        );
    }

    #[test]
    fn a_window_is_found_by_the_control_sockets_its_viewer_uses() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = directory.path().join("run");
        let sockets = SocketDirectory::new(runtime.join("agent-board"));
        fs::create_dir(&runtime).unwrap();
        sockets.ensure().unwrap();
        let by_another_path = directory.path().join("link");
        std::os::unix::fs::symlink(&runtime, &by_another_path).unwrap();
        let elsewhere = directory.path().join("elsewhere");
        let home = directory.path();
        let table: [(&str, Environment, bool); 5] = [
            (
                "own",
                &[("AGENT_BOARD_RUNTIME_DIR", &runtime), ("HOME", home)],
                true,
            ),
            (
                "own by another path",
                &[("XDG_RUNTIME_DIR", &by_another_path), ("HOME", home)],
                true,
            ),
            (
                "another",
                &[("AGENT_BOARD_RUNTIME_DIR", &elsewhere), ("HOME", home)],
                false,
            ),
            (
                "another before its own",
                &[
                    ("AGENT_BOARD_RUNTIME_DIR", &elsewhere),
                    ("XDG_RUNTIME_DIR", &runtime),
                    ("HOME", home),
                ],
                false,
            ),
            ("not shown", &[], true),
        ];

        for (index, (case, environment, is_found)) in table.into_iter().enumerate() {
            let name = unique_name(&format!("sockets-{index}"));
            let words = [ATTACH, OPENING, WORD, name.as_str()];
            let _viewer = Viewer::running(BINARY, &words, environment, &directory);

            assert_eq!(
                has_window(Path::new(LAUNCHER), &sockets, &name),
                is_found,
                "{case}"
            );
        }
    }

    #[test]
    fn nothing_is_found_before_a_terminal_attaches() {
        assert_eq!(watch(&unique_name("alone")).window_ancestry(), Ok(None));
    }

    #[test]
    fn the_ancestry_is_that_of_the_opening_s_viewer_among_others_of_the_session() {
        let directory = tempfile::tempdir().unwrap();
        let name = unique_name("among");
        let mut watch = watch(&name);
        let by_hand = Viewer::with_words(&[ATTACH, name.as_str()], &directory);
        let another = Viewer::of_opening("0ddba115", name.as_str(), &directory);
        assert_eq!(
            watch.window_ancestry(),
            Ok(None),
            "{} {}",
            by_hand.pid(),
            another.pid()
        );

        let viewer = Viewer::of_opening(WORD, name.as_str(), &directory);
        let ancestry = watch.window_ancestry().unwrap().unwrap();

        assert_eq!(ancestry[..2], [viewer.pid(), std::process::id()]);
    }

    #[test]
    fn a_viewer_that_was_found_is_kept() {
        let directory = tempfile::tempdir().unwrap();
        let name = unique_name("kept");
        let mut watch = watch(&name);
        let viewer = Viewer::of_opening(WORD, name.as_str(), &directory);
        let found = watch.window_ancestry();
        assert!(matches!(found, Ok(Some(_))), "{found:?}");

        drop(viewer);

        assert_eq!(watch.window_ancestry(), found);
    }
}
