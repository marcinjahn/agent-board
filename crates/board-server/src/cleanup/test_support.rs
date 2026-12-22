//! A state directory and a runtime directory made up for a test.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use board_session_host::socket_dir::SessionName;
use rustix::fs::{AtFlags, CWD, Mode, Timespec, Timestamps, mkfifoat, utimensat};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{Directories, Present, SessionHosts};

pub(super) const DAY: Duration = Duration::from_hours(24);
pub(super) const OLD: Duration = Duration::from_hours(24 * 30);

/// The time every fixture's ages are counted from.
pub(super) fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// Stops the test unless `directory` really lies below the directory for temporary files.
pub(crate) fn assert_is_temporary(directory: &Path) {
    let temporary = fs::canonicalize(std::env::temp_dir()).unwrap();
    let directory = fs::canonicalize(directory).unwrap();
    assert!(
        directory.starts_with(&temporary) && directory != temporary,
        "{} is not below {}",
        directory.display(),
        temporary.display()
    );
}

pub(super) fn name(name: &str) -> SessionName {
    name.parse().unwrap()
}

/// Nothing is live, starting or there.
pub(super) fn nothing_present() -> Present {
    Present {
        live: BTreeSet::new(),
        unprobed: BTreeMap::new(),
        session_hosts: SessionHosts::There(BTreeSet::new()),
        starting: BTreeSet::new(),
    }
}

pub(super) struct Fixture {
    root: TempDir,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        assert_is_temporary(root.path());
        for directory in ["state", "run", "outside"] {
            fs::create_dir(root.path().join(directory)).unwrap();
        }
        Self { root }
    }

    /// The directory that holds `state`, `run` and `outside`, which everything here is named from.
    pub(super) fn root(&self) -> &Path {
        self.root.path()
    }

    pub(super) fn directories(&self) -> Directories {
        self.directories_at("state", Some("run"))
    }

    pub(super) fn directories_at(&self, state: &str, runtime: Option<&str>) -> Directories {
        let runtime = runtime.map(|runtime| self.root().join(runtime));
        let directories = Directories::open(&self.root().join(state), runtime.as_deref()).unwrap();
        let root = fs::canonicalize(self.root()).unwrap();
        assert!(directories.state().starts_with(&root));
        if let Some(runtime) = directories.runtime() {
            assert!(runtime.path().starts_with(&root));
        }
        directories
    }

    fn make(&self, path: impl AsRef<Path>, make: impl FnOnce(&Path)) -> PathBuf {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        make(&path);
        path
    }

    /// Makes a file last written `age` ago.
    pub(super) fn file(&self, path: impl AsRef<Path>, content: &str, age: Duration) {
        let path = self.make(path, |path| fs::write(path, content).unwrap());
        set_age(&path, age);
    }

    pub(super) fn directory(&self, path: impl AsRef<Path>, age: Duration) {
        let path = self.make(path, |path| fs::create_dir_all(path).unwrap());
        set_age(&path, age);
    }

    pub(super) fn symlink(&self, path: impl AsRef<Path>, to: &str, age: Duration) {
        let to = self.root().join(to);
        let path = self.make(path, |path| symlink(to, path).unwrap());
        set_age(&path, age);
    }

    pub(super) fn fifo(&self, path: impl AsRef<Path>, age: Duration) {
        let path = self.make(path, |path| {
            mkfifoat(CWD, path, Mode::RUSR | Mode::WUSR).unwrap();
        });
        set_age(&path, age);
    }

    pub(super) fn socket(&self, path: impl AsRef<Path>, age: Duration) {
        let path = self.make(path, |path| drop(UnixListener::bind(path).unwrap()));
        set_age(&path, age);
    }

    pub(super) fn board(&self, sid: &str, link: Option<&str>, age: Duration) {
        let mut board = board();
        if let Some(name) = link {
            board["link"] =
                json!({"name": name, "programPid": 1, "location": "host", "cwd": "/made/up"});
        }
        self.board_of(sid, &board, age);
    }

    pub(super) fn board_of(&self, sid: &str, board: &Value, age: Duration) {
        self.file(format!("state/boards/{sid}.json"), &board.to_string(), age);
    }

    /// Makes a session with a board linked to the session host `<sid>-host`, a registration
    /// record, a lifeline file and the files of that session host.
    pub(super) fn session(&self, sid: &str, age: Duration) {
        let host = format!("{sid}-host");
        self.board(sid, Some(&host), age);
        self.file(format!("state/sessions/{sid}.json"), "{}", age);
        self.file(format!("state/lifelines/{sid}"), "", age);
        self.file(format!("run/{host}.lock"), "", age);
        self.socket(format!("run/{host}.sock"), age);
    }

    /// Holds the lifeline of `sid`, as a live session does, until the returned file is dropped.
    pub(super) fn hold_lifeline(&self, sid: &str) -> File {
        let lifeline = File::open(self.root().join("state/lifelines").join(sid)).unwrap();
        lifeline.try_lock().unwrap();
        lifeline
    }

    pub(super) fn set_age(&self, path: &str, age: Duration) {
        set_age(&self.root().join(path), age);
    }

    /// Everything below the root: type, size, time of the last change and link target by path.
    pub(super) fn tree(&self) -> BTreeMap<PathBuf, String> {
        self.describe(|metadata| format!("{} {:?}", metadata.len(), metadata.modified().unwrap()))
    }

    /// As [`Self::tree`], without what changes in a directory when something in it is removed.
    pub(super) fn tree_of_files(&self) -> BTreeMap<PathBuf, String> {
        self.describe(|metadata| {
            if metadata.is_dir() {
                return String::new();
            }
            format!("{} {:?}", metadata.len(), metadata.modified().unwrap())
        })
    }

    fn describe(&self, measures: impl Fn(&Metadata) -> String) -> BTreeMap<PathBuf, String> {
        let mut tree = BTreeMap::new();
        let mut directories = vec![self.root().to_owned()];
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                let metadata = fs::symlink_metadata(&path).unwrap();
                let description = format!(
                    "{:?} {} {:?}",
                    metadata.file_type(),
                    measures(&metadata),
                    fs::read_link(&path).ok()
                );
                if metadata.is_dir() {
                    directories.push(path.clone());
                }
                tree.insert(path, description);
            }
        }
        tree
    }
}

/// A board without a link.
pub(super) fn board() -> Value {
    json!({"version": 1, "seq": 1, "session": {"title": "Made up"}, "items": {}, "deliveries": {}})
}

fn set_age(path: &Path, age: Duration) {
    set_modified(path.as_os_str(), now() - age);
}

/// Sets the time of the entry itself, also of a symlink.
pub(super) fn set_modified(path: &OsStr, modified: SystemTime) {
    let since_epoch = modified.duration_since(UNIX_EPOCH).unwrap();
    let time = Timespec {
        tv_sec: since_epoch.as_secs().try_into().unwrap(),
        tv_nsec: since_epoch.subsec_nanos().into(),
    };
    let times = Timestamps {
        last_access: time,
        last_modification: time,
    };
    utimensat(CWD, path, &times, AtFlags::SYMLINK_NOFOLLOW).unwrap();
}
