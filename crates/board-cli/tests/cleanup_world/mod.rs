//! Everything a cleanup may look at, made up in temporary directories, and the whole of it taken
//! down for comparison: the state directory, the runtime directory, the home with its skill
//! backups, and a directory outside them all that nothing may ever touch.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::{FileTypeExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use board_session_host::socket_dir::SocketDirectory;
use rustix::fs::{AtFlags, CWD, Timespec, Timestamps, utimensat};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::assert_temporary;

pub const DAY: Duration = Duration::from_hours(24);
/// The age of what is meant to go: past the default of a week, and short of the 30 days at which
/// a server removes boards by itself when it starts.
pub const OLD: Duration = Duration::from_hours(10 * 24);

const BACKUPS: [(&str, Duration); 2] = [
    (
        "board-skill-backup-20231114T221320Z",
        Duration::from_hours(3 * 365 * 24),
    ),
    ("board-skill-backup-20260101T000000Z", OLD),
];
const NOT_REMOVED: &str = "\nNot removed (skill backups, which you can delete by hand):\n";
/// What a running server writes in its state directory whatever a test does.
const SERVER_FILES: [&str; 3] = [
    "state/events.jsonl",
    "state/server.lock",
    "state/server.log",
];

/// Where one board keeps what it has, and the directory outside of it.
pub struct World {
    state: PathBuf,
    home: PathBuf,
    runtime: PathBuf,
    /// Directly under the system's temporary directory, so that a path out of the runtime
    /// directory can be spelt relative to it.
    outside: TempDir,
    /// What every age is counted from.
    now: SystemTime,
    held: RefCell<Vec<File>>,
}

impl World {
    /// The world of the board with these directories, with its two skill backups and a few old
    /// files outside, and nothing else yet. Worlds counted from the same `now` hold files of the
    /// same times.
    pub fn new(state: &Path, home: &Path, runtime: &Path, now: SystemTime) -> Self {
        for directory in [state, home, runtime] {
            assert_temporary(directory);
        }
        let outside = TempDir::new().expect("a directory outside");
        assert_temporary(outside.path());
        let world = Self {
            state: state.to_owned(),
            home: home.to_owned(),
            runtime: runtime.to_owned(),
            outside,
            now,
            held: RefCell::new(Vec::new()),
        };
        // A runtime directory that is not there stays so.
        if runtime.exists() {
            SocketDirectory::new(world.sockets())
                .ensure()
                .expect("the socket directory");
        }
        for (name, age) in BACKUPS {
            let skill = world.backup(name).join("SKILL.md");
            world.file(&skill, "made up", age);
            world.age(&world.backup(name), age);
        }
        world.file(&world.outside("kept.json"), "{}", OLD);
        world.file(&world.outside("nested/kept.txt"), "made up", OLD);
        world
    }

    pub fn state(&self, name: &str) -> PathBuf {
        self.state.join(name)
    }

    /// The directory of the control sockets.
    pub fn sockets(&self) -> PathBuf {
        self.runtime.join("session-board")
    }

    pub fn socket_file(&self, name: &str) -> PathBuf {
        self.sockets().join(name)
    }

    pub fn outside(&self, name: &str) -> PathBuf {
        self.outside.path().join(name)
    }

    /// Moves the directory `name` of the state directory outside, where it keeps its times, and
    /// returns where it is now.
    pub fn move_outside(&self, name: &str, to: &str) -> PathBuf {
        let from = self.state(name);
        let to = self.outside(to);
        // The two may be on different file systems.
        copy_with_times(&from, &to);
        fs::remove_dir_all(from).expect("the directory is moved");
        to
    }

    fn backup(&self, name: &str) -> PathBuf {
        self.home.join(".claude").join(name)
    }

    /// Sets when `path` itself, which may be a symlink or a socket, was last changed.
    pub fn age(&self, path: &Path, age: Duration) {
        let since_epoch = (self.now - age)
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("a time after 1970");
        let time = Timespec {
            tv_sec: i64::try_from(since_epoch.as_secs()).expect("a time that fits"),
            tv_nsec: since_epoch.subsec_nanos().into(),
        };
        let times = Timestamps {
            last_access: time,
            last_modification: time,
        };
        utimensat(CWD, path, &times, AtFlags::SYMLINK_NOFOLLOW).expect("a file time");
    }

    pub fn file(&self, path: &Path, content: &str, age: Duration) {
        fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        fs::write(path, content).expect("a file");
        self.age(path, age);
    }

    pub fn link(&self, path: &Path, target: &Path, age: Duration) {
        fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        symlink(target, path).expect("a symlink");
        self.age(path, age);
    }

    /// A file in the state directory.
    pub fn state_entry(&self, name: &str, age: Duration) {
        self.file(&self.state(name), "made up", age);
    }

    pub fn board(&self, sid: &str, link: Option<&str>, age: Duration) {
        let path = self.state(&format!("boards/{sid}.json"));
        self.file(&path, &board_content(sid, link), age);
    }

    /// A dead session's board, registration record and lifeline file.
    pub fn session(&self, sid: &str, link: Option<&str>, age: Duration) {
        self.board(sid, link, age);
        self.state_entry(&format!("sessions/{sid}.json"), age);
        self.file(&self.state(&format!("lifelines/{sid}")), "", age);
    }

    /// Holds the lifeline of `sid` for the rest of the world, as a running session does.
    pub fn hold_lifeline(&self, sid: &str) {
        let lifeline = File::options()
            .write(true)
            .open(self.state(&format!("lifelines/{sid}")))
            .expect("the lifeline");
        lifeline.lock().expect("the lifeline is held");
        self.held.borrow_mut().push(lifeline);
    }

    /// A watcher's directory with the file it keeps.
    pub fn watcher(&self, name: &str, age: Duration) {
        self.state_entry(&format!("watchers/{name}/pid"), age);
        self.age(&self.state(&format!("watchers/{name}")), age);
    }

    /// The images directory of a session host. The name of the file in it is not one the board
    /// gives, so that a running server does not remove it by itself.
    pub fn images(&self, host: &str, age: Duration) {
        self.state_entry(&format!("images/{host}/shot"), age);
        self.age(&self.state(&format!("images/{host}")), age);
    }

    /// The claim, the socket nothing listens on and the errors of a session host that is gone.
    pub fn leftover_host_files(&self, name: &str) {
        for file in [
            format!("{name}.lock"),
            format!("{name}.error"),
            format!(".{name}.error.123"),
        ] {
            self.file(&self.socket_file(&file), "", OLD);
        }
        let socket = self.socket_file(&format!("{name}.sock"));
        drop(UnixListener::bind(&socket).expect("a socket"));
        self.age(&socket, OLD);
    }

    /// Every kind of thing a cleanup removes, and what it never does. [`POPULATED_REMOVED`] is
    /// what goes of it.
    pub fn populate(&self) {
        self.session("dead", None, OLD);
        self.session("linked", Some("harbor-app-1"), OLD + DAY);
        self.leftover_host_files("harbor-app-1");
        self.images("harbor-app-1", OLD);
        self.images("gone-host", OLD);
        self.file(&self.socket_file("gone-host.error"), "made up", OLD);
        self.state_entry("sessions/orphan.json", OLD);
        self.state_entry("lifelines/orphan-line", OLD);
        self.watcher("old-watcher", OLD);
        self.state_entry("layouts/window-1.json", OLD);
        for unfinished in [
            "boards/x.json.tmp",
            "sessions/y.json.tmp",
            "layouts/z.json.tmp",
            "recent-directories.tmp",
        ] {
            self.state_entry(unfinished, OLD);
        }

        self.session("recent", None, DAY);
        self.session("live", None, 2 * OLD);
        self.hold_lifeline("live");
        self.board("unclear", Some("not a name"), OLD);
        self.watcher("fresh-watcher", Duration::from_mins(5));
        for never in ["recent-directories.json", "notes.txt", "boards/README"] {
            self.state_entry(never, 3 * OLD);
        }
        self.file(&self.socket_file("unrelated.txt"), "made up", OLD);
    }

    pub fn snapshot(&self) -> Snapshot {
        let roots = [
            ("state", self.state.as_path()),
            ("runtime", &self.runtime),
            ("home", &self.home),
            ("outside", self.outside.path()),
        ];
        let mut nodes = BTreeMap::new();
        for (root, path) in roots {
            take_down(path, root, &mut nodes);
        }
        Snapshot(nodes)
    }

    /// Asserts that `stdout` names both skill backups as not removed.
    pub fn assert_names_backups(&self, stdout: &str) {
        let (_, section) = stdout
            .split_once(NOT_REMOVED)
            .unwrap_or_else(|| panic!("no skill backups in: {stdout}"));
        for (name, _) in BACKUPS {
            let path = self.backup(name);
            assert!(section.contains(&path.display().to_string()), "{stdout}");
        }
    }
}

/// What [`World::populate`] makes and a cleanup removes, as [`Snapshot::without`] takes it.
pub const POPULATED_REMOVED: [&str; 20] = [
    "state/boards/dead.json",
    "state/sessions/dead.json",
    "state/lifelines/dead",
    "state/boards/linked.json",
    "state/sessions/linked.json",
    "state/lifelines/linked",
    "state/sessions/orphan.json",
    "state/lifelines/orphan-line",
    "state/images/harbor-app-1",
    "state/images/gone-host",
    "state/watchers/old-watcher",
    "state/layouts/window-1.json",
    "state/boards/x.json.tmp",
    "state/sessions/y.json.tmp",
    "state/layouts/z.json.tmp",
    "state/recent-directories.tmp",
    "runtime/session-board/harbor-app-1.lock",
    "runtime/session-board/harbor-app-1.sock",
    "runtime/session-board/harbor-app-1.error",
    "runtime/session-board/.harbor-app-1.error.123",
];

/// The leftover of a session host that no board names, which [`World::populate`] makes too.
pub const POPULATED_GONE_HOST: &str = "runtime/session-board/gone-host.error";

pub fn board_content(sid: &str, link: Option<&str>) -> String {
    let mut board = json!({
        "version": 1,
        "seq": 1,
        "session": {"title": format!("Made up {sid}")},
        "items": {},
        "deliveries": {},
    });
    if let Some(name) = link {
        board["link"] = json!({
            "name": name,
            "programPid": std::process::id(),
            "location": "host",
            "cwd": "/made-up",
        });
    }
    Value::to_string(&board)
}

/// Every file, directory, symlink and socket below the four directories, by its path from a name
/// for its directory.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Snapshot(BTreeMap<String, Node>);

#[derive(Clone, PartialEq, Eq, Debug)]
struct Node {
    content: Content,
    modified: SystemTime,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Content {
    Directory,
    File(String),
    Symlink(PathBuf),
    Socket,
}

impl Snapshot {
    /// Without `paths` and whatever is below them. Each of them must be there.
    pub fn without<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut nodes = self.0.clone();
        for path in paths {
            assert!(nodes.remove(path).is_some(), "there is no {path}");
            let below = format!("{path}/");
            nodes.retain(|name, _| !name.starts_with(&below));
        }
        Self(nodes)
    }

    fn without_server_files(&self) -> Self {
        let mut nodes = self.0.clone();
        nodes.retain(|name, _| !SERVER_FILES.contains(&name.as_str()));
        Self(nodes)
    }

    /// Asserts that everything is as `expected` after a removal: what a server writes by itself
    /// is left out, and so are the times of directories, which change as entries go.
    pub fn assert_left(&self, expected: &Self) {
        let settled = |snapshot: &Self| {
            let mut snapshot = snapshot.without_server_files();
            for node in snapshot.0.values_mut() {
                if node.content == Content::Directory {
                    node.modified = SystemTime::UNIX_EPOCH;
                }
            }
            snapshot
        };
        assert_eq!(settled(self), settled(expected));
    }
}

fn copy_with_times(from: &Path, to: &Path) {
    let metadata = fs::symlink_metadata(from).expect("something to copy");
    if metadata.is_dir() {
        fs::create_dir(to).expect("a directory");
        for entry in fs::read_dir(from).expect("a directory") {
            let entry = entry.expect("an entry");
            copy_with_times(&entry.path(), &to.join(entry.file_name()));
        }
    } else {
        fs::copy(from, to).expect("a copy");
    }
    let modified = metadata.modified().expect("a time");
    File::open(to)
        .and_then(|copy| copy.set_modified(modified))
        .expect("the time of the copy");
}

fn take_down(path: &Path, name: &str, nodes: &mut BTreeMap<String, Node>) {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => panic!("cannot look at {}: {error}", path.display()),
    };
    let kind = metadata.file_type();
    let content = if kind.is_symlink() {
        Content::Symlink(fs::read_link(path).expect("a link's target"))
    } else if kind.is_dir() {
        for entry in fs::read_dir(path).expect("a directory") {
            let entry = entry.expect("an entry");
            let below = format!("{name}/{}", entry.file_name().to_string_lossy());
            take_down(&entry.path(), &below, nodes);
        }
        Content::Directory
    } else if kind.is_socket() {
        Content::Socket
    } else {
        Content::File(String::from_utf8_lossy(&fs::read(path).expect("a file")).into_owned())
    };
    nodes.insert(
        name.to_owned(),
        Node {
            content,
            modified: metadata.modified().expect("a time"),
        },
    );
}
