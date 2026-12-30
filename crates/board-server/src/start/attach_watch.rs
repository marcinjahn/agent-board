//! Watching a terminal attach to a session that already runs.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::{fs, io};

use board_core::procfs;
use board_desktop::placement::{SessionWatch, Stopped};
use board_session_host::socket_dir::SessionName;

/// The launcher's command that attaches the terminal it runs in to a session.
pub(super) const ATTACH: &str = "attach";

/// Watches for the viewers that attach to the session `name` after this was made. One that was
/// attached before belongs to another window and is passed over.
///
/// A terminal the user attaches meanwhile, or one of another board with a session of the same name,
/// looks the same. So every viewer found is taken in, and the window that is new tells which one is
/// meant.
#[derive(Debug)]
pub(super) struct AttachWatch {
    launcher: PathBuf,
    name: SessionName,
    /// The viewers that ran before and those taken in since.
    known: HashSet<u32>,
    /// The ancestries of the viewers taken in, one after the other.
    ancestry: Vec<u32>,
}

impl AttachWatch {
    /// # Errors
    ///
    /// Returns the I/O error when the processes that run already cannot be listed.
    pub fn new(launcher: &Path, name: &SessionName) -> io::Result<Self> {
        Ok(Self {
            launcher: launcher.to_owned(),
            name: name.clone(),
            known: viewers(launcher, name)?.into_iter().collect(),
            ancestry: Vec::new(),
        })
    }

    fn take_in_new_viewers(&mut self) {
        let viewers = viewers(&self.launcher, &self.name).unwrap_or_else(|error| {
            tracing::debug!("cannot list the processes: {error}");
            Vec::new()
        });
        for viewer in viewers {
            if self.known.insert(viewer) {
                self.ancestry
                    .extend(procfs::self_and_ancestors(viewer, procfs::parent));
            }
        }
    }
}

impl SessionWatch for AttachWatch {
    /// That of the viewers, as the session host is not in the window that attaches to it.
    fn window_ancestry(&mut self) -> Result<Option<Vec<u32>>, Stopped> {
        self.take_in_new_viewers();
        Ok((!self.ancestry.is_empty()).then(|| self.ancestry.clone()))
    }
}

/// The processes that attach to the session `name`.
fn viewers(launcher: &Path, name: &SessionName) -> io::Result<Vec<u32>> {
    Ok(procfs::processes()?
        .into_iter()
        .filter(|pid| {
            fs::read(format!("/proc/{pid}/cmdline"))
                .is_ok_and(|command_line| is_viewer(&command_line, launcher, name))
        })
        .collect())
}

/// Whether `command_line`, as `/proc` gives it, is that of the launcher's binary attaching to the
/// session `name`.
///
/// The launcher is a script that replaces itself with a binary of the same name in another
/// directory, so only the name of the program is compared. A terminal or a shell that is told to
/// run the launcher has more words than these three.
fn is_viewer(command_line: &[u8], launcher: &Path, name: &SessionName) -> bool {
    let Some(words) = command_line.strip_suffix(b"\0") else {
        return false;
    };
    let words: Vec<&[u8]> = words.split(|byte| *byte == 0).collect();
    let [program, command, session] = words[..] else {
        return false;
    };
    Path::new(OsStr::from_bytes(program)).file_name() == launcher.file_name()
        && command == ATTACH.as_bytes()
        && session == name.as_str().as_bytes()
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    use super::*;

    const LAUNCHER: &str = "/checkout/bin/agent-board";
    const BINARY: &str = "/checkout/.bin/agent-board";

    /// A process with the words of a viewer, which ends when it is dropped.
    struct Viewer(Child);

    impl Viewer {
        /// A shell called as the binary is, for which `attach` is a script in its directory that
        /// waits for a line.
        fn attached_to(name: &str, directory: &tempfile::TempDir) -> Self {
            fs::write(directory.path().join(ATTACH), "read -r line\n").unwrap();
            let child = Command::new("/bin/sh")
                .arg0(BINARY)
                .args([ATTACH, name])
                .current_dir(directory.path())
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            Self(child)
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
        AttachWatch::new(Path::new(LAUNCHER), name).unwrap()
    }

    #[test]
    fn only_the_launcher_s_binary_attaching_to_the_session_is_its_viewer() {
        let table: [(&[&str], bool); 9] = [
            (&[BINARY, "attach", "work"], true),
            (&[LAUNCHER, "attach", "work"], true),
            (&["/bin/sh", LAUNCHER, "attach", "work"], false),
            (&["term", "-e", LAUNCHER, "attach", "work"], false),
            (&["/checkout/.bin/other", "attach", "work"], false),
            (&[BINARY, "attach", "work-2"], false),
            (&[BINARY, "launch", "work"], false),
            (&[BINARY, "attach"], false),
            (&[], false),
        ];

        for (words, is_one) in table {
            let command_line = words.join("\0") + "\0";
            assert_eq!(
                is_viewer(
                    command_line.as_bytes(),
                    Path::new(LAUNCHER),
                    &"work".parse().unwrap()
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
    fn the_ancestry_is_that_of_the_viewer_that_attached_since() {
        let directory = tempfile::tempdir().unwrap();
        let name = unique_name("since");
        let earlier = Viewer::attached_to(name.as_str(), &directory);
        let mut watch = watch(&name);
        assert_eq!(watch.window_ancestry(), Ok(None), "{}", earlier.pid());
        let other = Viewer::attached_to(unique_name("other").as_str(), &directory);
        assert_eq!(watch.window_ancestry(), Ok(None), "{}", other.pid());

        let viewer = Viewer::attached_to(name.as_str(), &directory);
        let ancestry = watch.window_ancestry().unwrap().unwrap();

        assert_eq!(ancestry[..2], [viewer.pid(), std::process::id()]);
    }

    #[test]
    fn a_viewer_of_another_window_does_not_hide_the_one_that_attaches_after_it() {
        let directory = tempfile::tempdir().unwrap();
        let name = unique_name("both");
        let mut watch = watch(&name);
        let another = Viewer::attached_to(name.as_str(), &directory);
        let first = watch.window_ancestry().unwrap().unwrap();
        assert_eq!(first[0], another.pid());

        let viewer = Viewer::attached_to(name.as_str(), &directory);
        let ancestry = watch.window_ancestry().unwrap().unwrap();

        assert!(ancestry.starts_with(&first), "{ancestry:?}");
        assert_eq!(
            ancestry[first.len()..][..2],
            [viewer.pid(), std::process::id()]
        );
    }

    #[test]
    fn a_viewer_that_was_found_is_kept() {
        let directory = tempfile::tempdir().unwrap();
        let name = unique_name("kept");
        let mut watch = watch(&name);
        let viewer = Viewer::attached_to(name.as_str(), &directory);
        let found = watch.window_ancestry();
        assert!(matches!(found, Ok(Some(_))), "{found:?}");

        drop(viewer);

        assert_eq!(watch.window_ancestry(), found);
    }
}
