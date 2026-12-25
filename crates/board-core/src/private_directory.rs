//! The directory of what no page, session or cage may read: only its user can open it, and every
//! file in it is that user's alone.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::store::{replace_durably, unfinished_path};

const DIRECTORY_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;
const OTHERS_RIGHTS: u32 = 0o077;

#[derive(Debug, thiserror::Error)]
pub enum PrivateDirectoryError {
    #[error("{} belongs to another user", .0.display())]
    ForeignOwner(PathBuf),
    #[error("{} is open to other users (mode {mode:04o})", path.display())]
    OpenToOthers { path: PathBuf, mode: u32 },
    #[error("{} is not a directory", .0.display())]
    NotADirectory(PathBuf),
    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl PrivateDirectoryError {
    fn io(action: &'static str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            action,
            path: path.to_owned(),
            source,
        }
    }
}

/// A private directory, which is made only once something is written to it. One that is there
/// must belong to the user and give nobody else any right, and is never changed to do so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateDirectory {
    path: PathBuf,
}

impl PrivateDirectory {
    /// Touches nothing on disk.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Makes the directory with mode `0700`, and any missing one above it, or checks the one that
    /// is there.
    ///
    /// # Errors
    ///
    /// Returns [`PrivateDirectoryError`] when what is there is no directory, belongs to another
    /// user or is open to others, or when the directory cannot be made.
    pub fn ensure(&self) -> Result<(), PrivateDirectoryError> {
        if self.check()? {
            return Ok(());
        }
        self.create()
            .map_err(PrivateDirectoryError::io("create", &self.path))?;
        // Something else may have taken the place in the meantime.
        if self.check()? {
            Ok(())
        } else {
            Err(PrivateDirectoryError::NotADirectory(self.path.clone()))
        }
    }

    /// Replaces the file `name` with `content` durably, making the directory if it is missing.
    /// The content is at no time in a file that others can read. One writer at a time.
    ///
    /// # Errors
    ///
    /// Returns [`PrivateDirectoryError`] when the directory is refused, see
    /// [`PrivateDirectory::ensure`], or the file cannot be written.
    pub fn write(&self, name: &str, content: &[u8]) -> Result<(), PrivateDirectoryError> {
        self.ensure()?;
        let file = self.path.join(name);
        write_private(&file, content).map_err(PrivateDirectoryError::io("write", &file))
    }

    /// The content of the file `name`; `None` when there is no such file or no directory, which
    /// is then not made.
    ///
    /// # Errors
    ///
    /// Returns [`PrivateDirectoryError`] when the directory or the file belongs to another user
    /// or is open to others, or cannot be read.
    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>, PrivateDirectoryError> {
        if !self.check()? {
            return Ok(None);
        }
        let path = self.path.join(name);
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(PrivateDirectoryError::io("open", &path)(error)),
        };
        let metadata = file
            .metadata()
            .map_err(PrivateDirectoryError::io("inspect", &path))?;
        check_private(&path, &metadata)?;
        let mut content = Vec::new();
        file.read_to_end(&mut content)
            .map_err(PrivateDirectoryError::io("read", &path))?;
        Ok(Some(content))
    }

    /// Whether the directory is there; one that is there and not private is an error.
    fn check(&self) -> Result<bool, PrivateDirectoryError> {
        match fs::metadata(&self.path) {
            Ok(metadata) if !metadata.is_dir() => {
                Err(PrivateDirectoryError::NotADirectory(self.path.clone()))
            }
            Ok(metadata) => check_private(&self.path, &metadata).map(|()| true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(PrivateDirectoryError::io("inspect", &self.path)(error)),
        }
    }

    fn create(&self) -> io::Result<()> {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        DirBuilder::new()
            .recursive(true)
            .mode(DIRECTORY_MODE)
            .create(parent)?;
        match DirBuilder::new().mode(DIRECTORY_MODE).create(&self.path) {
            Ok(()) => {
                // The umask may have cut the creation mode.
                fs::set_permissions(&self.path, Permissions::from_mode(DIRECTORY_MODE))?;
                File::open(parent)?.sync_all()
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error),
        }
    }
}

fn check_private(path: &Path, metadata: &fs::Metadata) -> Result<(), PrivateDirectoryError> {
    if metadata.uid() != rustix::process::geteuid().as_raw() {
        return Err(PrivateDirectoryError::ForeignOwner(path.to_owned()));
    }
    let mode = metadata.mode() & 0o7777;
    if mode & OTHERS_RIGHTS != 0 {
        return Err(PrivateDirectoryError::OpenToOthers {
            path: path.to_owned(),
            mode,
        });
    }
    Ok(())
}

fn write_private(file: &Path, content: &[u8]) -> io::Result<()> {
    let tmp = unfinished_path(file);
    // A leftover of an interrupted write would keep its own mode.
    match fs::remove_file(&tmp) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(&tmp)?;
    // The umask may have cut the creation mode.
    out.set_permissions(Permissions::from_mode(FILE_MODE))?;
    replace_durably(out, &tmp, file, content)
}

#[cfg(test)]
mod tests {
    use rustix::fs::Mode;
    use tempfile::TempDir;

    use super::*;

    const NAME: &str = "secret.json";

    fn private() -> (TempDir, PrivateDirectory) {
        let root = tempfile::tempdir().expect("temporary directory");
        let directory = PrivateDirectory::new(root.path().join("state/private"));
        (root, directory)
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).expect("metadata").mode() & 0o7777
    }

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, Permissions::from_mode(mode)).expect("permissions");
    }

    /// Restores the process's umask, also when the test fails.
    struct Umask(Mode);

    impl Umask {
        fn loose() -> Self {
            Self(rustix::process::umask(Mode::empty()))
        }
    }

    impl Drop for Umask {
        fn drop(&mut self) {
            rustix::process::umask(self.0);
        }
    }

    #[test]
    fn reading_makes_nothing() {
        let (root, directory) = private();

        assert_eq!(directory.read(NAME).expect("no directory"), None);
        assert!(!root.path().join("state").exists());
    }

    #[test]
    fn what_is_written_is_read_back_and_replaced() {
        let (_root, directory) = private();

        directory.write(NAME, b"first").expect("written");
        directory.write(NAME, b"second").expect("replaced");

        assert_eq!(
            directory.read(NAME).expect("read"),
            Some(b"second".to_vec())
        );
        assert_eq!(directory.read("other.json").expect("read"), None);
        assert_eq!(fs::read_dir(directory.path()).expect("listed").count(), 1);
    }

    #[test]
    fn the_directory_and_its_file_are_the_users_alone_under_a_loose_umask() {
        let (root, directory) = private();
        let _umask = Umask::loose();

        directory.write(NAME, b"secret").expect("written");

        assert_eq!(mode(&root.path().join("state")), 0o700);
        assert_eq!(mode(directory.path()), 0o700);
        assert_eq!(mode(&directory.path().join(NAME)), 0o600);
    }

    #[test]
    fn a_leftover_of_an_interrupted_write_does_not_pass_its_mode_on() {
        let (_root, directory) = private();
        directory.ensure().expect("made");
        let leftover = directory.path().join("secret.tmp");
        fs::write(&leftover, "half").expect("leftover");
        set_mode(&leftover, 0o644);

        directory.write(NAME, b"whole").expect("written");

        assert_eq!(mode(&directory.path().join(NAME)), 0o600);
        assert!(!leftover.exists());
    }

    #[test]
    fn a_directory_open_to_others_is_refused_and_left_as_it_is() {
        for open in [0o750, 0o705, 0o701, 0o777] {
            let (_root, directory) = private();
            directory.ensure().expect("made");
            set_mode(directory.path(), open);

            for error in [
                directory.ensure().expect_err("refused"),
                directory.write(NAME, b"secret").expect_err("refused"),
                directory.read(NAME).expect_err("refused"),
            ] {
                assert!(
                    matches!(&error, PrivateDirectoryError::OpenToOthers { mode, .. } if *mode == open),
                    "{open:o}: {error}"
                );
            }
            assert_eq!(mode(directory.path()), open);
            assert!(!directory.path().join(NAME).exists());
        }
    }

    #[test]
    fn a_file_open_to_others_is_refused_and_left_as_it_is() {
        for open in [0o640, 0o604, 0o620] {
            let (_root, directory) = private();
            directory.write(NAME, b"secret").expect("written");
            let file = directory.path().join(NAME);
            set_mode(&file, open);

            let error = directory.read(NAME).expect_err("refused");

            assert!(
                matches!(&error, PrivateDirectoryError::OpenToOthers { mode, .. } if *mode == open),
                "{open:o}: {error}"
            );
            assert_eq!(mode(&file), open);
        }
    }

    #[test]
    fn a_file_in_the_place_of_the_directory_is_refused() {
        let (root, _) = private();
        let path = root.path().join("file");
        fs::write(&path, "").expect("a file");

        let error = PrivateDirectory::new(&path)
            .write(NAME, b"secret")
            .expect_err("no directory");

        assert!(
            matches!(&error, PrivateDirectoryError::NotADirectory(refused) if *refused == path),
            "{error}"
        );
    }
}
