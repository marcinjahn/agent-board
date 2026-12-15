//! The checkout the running binary belongs to.

use std::io;
use std::path::{Path, PathBuf};

/// A checkout of the board's repository, which holds the executables the commands start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    root: PathBuf,
}

impl Checkout {
    /// The checkout of the binary `exe`: the parent of the directory holding it, whatever that
    /// directory is called. Nothing is checked, so a binary outside a checkout simply finds none
    /// of the files below it.
    #[must_use]
    pub fn of_binary(exe: &Path) -> Self {
        let root = exe
            .parent()
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new("/"));
        Self {
            root: root.to_path_buf(),
        }
    }

    /// The checkout of the running binary, as the kernel resolved its path: a link to the binary
    /// leads to the checkout of the binary itself.
    ///
    /// # Errors
    ///
    /// Returns the error of [`std::env::current_exe`].
    pub fn from_current_exe() -> io::Result<Self> {
        std::env::current_exe().map(|exe| Self::of_binary(&exe))
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The board server's executable.
    #[must_use]
    pub fn board_server(&self) -> PathBuf {
        self.root.join("bin/board-server")
    }

    /// The `session-board` launcher the skill and the hooks call.
    #[must_use]
    pub fn session_board(&self) -> PathBuf {
        self.root.join("bin/session-board")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_is_the_parent_of_the_directory_holding_the_binary() {
        for exe in [
            "/opt/board/.bin/session-board",
            "/opt/board/bin/session-board",
        ] {
            let checkout = Checkout::of_binary(Path::new(exe));
            assert_eq!(checkout.root(), Path::new("/opt/board"), "{exe}");
        }
    }

    #[test]
    fn the_executables_are_found_below_the_root() {
        let checkout = Checkout::of_binary(Path::new("/opt/board/.bin/session-board"));
        assert_eq!(
            checkout.board_server(),
            PathBuf::from("/opt/board/bin/board-server")
        );
        assert_eq!(
            checkout.session_board(),
            PathBuf::from("/opt/board/bin/session-board")
        );
    }

    #[test]
    fn a_binary_at_the_top_of_the_file_system_has_the_root_for_its_checkout() {
        for exe in ["/session-board", "/bin/session-board"] {
            let checkout = Checkout::of_binary(Path::new(exe));
            assert_eq!(checkout.root(), Path::new("/"), "{exe}");
        }
    }

    #[test]
    fn the_running_binary_has_a_checkout() {
        let checkout = Checkout::from_current_exe().expect("the test binary has a path");
        assert!(checkout.root().is_absolute());
    }
}
