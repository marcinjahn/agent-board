//! Watching a terminal attach to a session that already runs.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use board_core::procfs;
use board_desktop::placement::{SessionWatch, Stopped};
use board_session_host::socket_dir::SessionName;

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

    fn find_viewer(&self) -> Option<u32> {
        let processes = procfs::processes()
            .inspect_err(|error| tracing::debug!("cannot list the processes: {error}"))
            .ok()?;
        processes.into_iter().find(|pid| {
            fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|command_line| {
                is_viewer(&command_line, &self.launcher, &self.name, &self.opening)
            })
        })
    }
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
/// directory, so only the name of the program is compared. A terminal or a shell that is told to
/// run the launcher has more words than these five.
fn is_viewer(command_line: &[u8], launcher: &Path, name: &SessionName, opening: &str) -> bool {
    let Some(words) = command_line.strip_suffix(b"\0") else {
        return false;
    };
    let words: Vec<&[u8]> = words.split(|byte| *byte == 0).collect();
    let [program, command, option, word, session] = words[..] else {
        return false;
    };
    Path::new(OsStr::from_bytes(program)).file_name() == launcher.file_name()
        && command == ATTACH.as_bytes()
        && option == OPENING.as_bytes()
        && word == opening.as_bytes()
        && session == name.as_str().as_bytes()
}

#[cfg(test)]
pub(super) mod tests {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    use super::*;

    const LAUNCHER: &str = "/checkout/bin/agent-board";
    const BINARY: &str = "/checkout/.bin/agent-board";
    const WORD: &str = "0badc0de";

    /// A process with the words of a viewer, which ends when it is dropped.
    pub(in super::super) struct Viewer(Child);

    impl Viewer {
        /// A shell called as the launcher's binary is, with `words` after it. The first of them is
        /// [`ATTACH`], which for the shell is a script in its directory that waits for a line.
        pub(in super::super) fn with_words(words: &[&str], directory: &tempfile::TempDir) -> Self {
            fs::write(directory.path().join(ATTACH), "read -r line\n").unwrap();
            let child = Command::new("/bin/sh")
                .arg0(BINARY)
                .args(words)
                .current_dir(directory.path())
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            Self(child)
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
