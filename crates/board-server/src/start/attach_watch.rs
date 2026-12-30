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

/// Watches for the viewer that attaches to the session `name` after this was made. One that was
/// attached before belongs to another window and is passed over.
#[derive(Debug)]
pub(super) struct AttachWatch {
    launcher: PathBuf,
    name: SessionName,
    /// The viewers that ran before.
    before: HashSet<u32>,
    ancestry: Option<Vec<u32>>,
}

impl AttachWatch {
    /// # Errors
    ///
    /// Returns the I/O error when the processes that run already cannot be listed.
    pub fn new(launcher: &Path, name: &SessionName) -> io::Result<Self> {
        Ok(Self {
            launcher: launcher.to_owned(),
            name: name.clone(),
            before: viewers(launcher, name)?.into_iter().collect(),
            ancestry: None,
        })
    }

    fn find(&self) -> Option<Vec<u32>> {
        let viewers = viewers(&self.launcher, &self.name)
            .inspect_err(|error| tracing::debug!("cannot list the processes: {error}"))
            .ok()?;
        let viewer = viewers.into_iter().find(|pid| !self.before.contains(pid))?;
        Some(procfs::self_and_ancestors(viewer, procfs::parent))
    }
}

impl SessionWatch for AttachWatch {
    /// The viewer's, as the session host is not in the window that attaches to it.
    fn window_ancestry(&mut self) -> Result<Option<Vec<u32>>, Stopped> {
        if self.ancestry.is_none() {
            self.ancestry = self.find();
        }
        Ok(self.ancestry.clone())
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
