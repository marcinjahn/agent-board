//! The board files of all sessions in the state directory.
//!
//! The server is the only writer. Board files are read in whatever format version they were
//! written in and upgraded in memory, so a file keeps its version until its board is next saved.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::board::{Board, NoSessionBoard, UNNUMBERED};
use crate::json::{python_repr, to_file_text};
use crate::lifeline;

const BOARDS: &str = "boards";
const LIFELINES: &str = "lifelines";
/// The directory in the state directory that holds the images the board took.
pub const IMAGES: &str = "images";
const BOARD_SUFFIX: &str = ".json";
/// The extension of the file a board is written to before it replaces the board's file.
const UNFINISHED_EXTENSION: &str = "tmp";

/// The steps that bring a board from each format version to the next, the first from a board
/// written before board files had a version. A change to the format adds its step at the end.
const UPGRADES: [fn(&mut Board); 1] = [upgrade_unversioned];

/// The format version boards are written in.
pub const BOARD_VERSION: usize = UPGRADES.len();

/// Brings a board written before board files had a format version up to version 1, in which the
/// board, each of its items and each hand-back has its number, and the board has its
/// `deliveries`. Those that lack a number were written before there were numbers.
fn upgrade_unversioned(board: &mut Board) {
    board.set_default("seq", UNNUMBERED);
    board.set_default("deliveries", Value::Object(serde_json::Map::new()));
    for (_, mut item) in board.items_mut() {
        item.set_default("seq", UNNUMBERED);
        if let Some(mut user) = item.user_mut() {
            user.set_default("seq", UNNUMBERED);
        }
    }
}

/// Brings a board from the format version it was written in up to the current one.
///
/// The board file itself keeps its version until the board is next saved: an upgrade gives the
/// same board however often it is made.
fn upgrade(board: &mut Board, version: usize) {
    for step in &UPGRADES[version..] {
        step(board);
    }
    board.set_version(BOARD_VERSION);
}

#[derive(Debug, thiserror::Error)]
enum FormatVersionError {
    #[error("its format version {} is no format version", python_repr(.0))]
    Invalid(Value),
    #[error(
        "it is in format version {0}, and this board server reads versions up to {max} only: \
         a newer board server wrote it",
        max = BOARD_VERSION
    )]
    Newer(u64),
}

/// The format version a board file was written in, 0 for one written before there were versions.
fn format_version(document: &Value) -> Result<usize, FormatVersionError> {
    match document.get("version") {
        None => Ok(0),
        Some(Value::Number(number)) => match number.as_u64() {
            Some(version) => match usize::try_from(version) {
                Ok(version) if version <= BOARD_VERSION => Ok(version),
                _ => Err(FormatVersionError::Newer(version)),
            },
            None => Err(FormatVersionError::Invalid(Value::Number(number.clone()))),
        },
        Some(other) => Err(FormatVersionError::Invalid(other.clone())),
    }
}

/// Why a board file cannot be read.
#[derive(Debug, thiserror::Error)]
enum ReadError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    FormatVersion(#[from] FormatVersionError),
    #[error(transparent)]
    NoSessionBoard(#[from] NoSessionBoard),
}

/// A board that exists but cannot be read.
#[derive(Debug, Clone, thiserror::Error)]
#[error("the board of session {sid} could not be read: {reason}")]
pub struct UnreadableBoard {
    pub sid: String,
    pub reason: String,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("session {sid} has no board yet; create it with `session-board session`")]
    NoBoard { sid: String },
    #[error(transparent)]
    Unreadable(#[from] UnreadableBoard),
}

/// A failure of the state directory itself.
#[derive(Debug, thiserror::Error)]
#[error("cannot {action} {}: {source}", path.display())]
pub struct StoreError {
    action: &'static str,
    path: PathBuf,
    #[source]
    source: io::Error,
}

impl StoreError {
    fn new(action: &'static str, path: &Path, source: io::Error) -> Self {
        Self {
            action,
            path: path.to_owned(),
            source,
        }
    }
}

/// A session's id with its board, or the reason the board cannot be read.
pub type ListedBoard = (String, Result<Board, UnreadableBoard>);

/// The state directory: the board of every session, their lifelines and the counter that
/// numbers every write.
#[derive(Debug)]
pub struct Store {
    state_dir: PathBuf,
    /// Set on first use from the boards on disk.
    sequence: OnceLock<AtomicI64>,
}

impl Store {
    /// Session ids are not checked here; they become file names, so the caller must have
    /// validated them.
    #[must_use]
    pub fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self {
            state_dir: state_dir.into(),
            sequence: OnceLock::new(),
        }
    }

    #[must_use]
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    #[must_use]
    pub fn boards_dir(&self) -> PathBuf {
        self.state_dir.join(BOARDS)
    }

    #[must_use]
    pub fn board_file(&self, sid: &str) -> PathBuf {
        self.boards_dir().join(format!("{sid}{BOARD_SUFFIX}"))
    }

    #[must_use]
    pub fn lifeline_file(&self, sid: &str) -> PathBuf {
        self.state_dir.join(LIFELINES).join(sid)
    }

    /// The session's board, in the current format.
    ///
    /// # Errors
    ///
    /// Returns [`LoadError::NoBoard`] when the session has none, and [`LoadError::Unreadable`]
    /// when its file cannot be read, is no JSON, is in a format version this code does not read,
    /// or holds no session board.
    pub fn load(&self, sid: &str) -> Result<Board, LoadError> {
        let file = self.board_file(sid);
        match read_board(&file) {
            Ok(board) => Ok(board),
            Err(ReadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                Err(LoadError::NoBoard {
                    sid: sid.to_owned(),
                })
            }
            Err(error) => Err(UnreadableBoard {
                sid: sid.to_owned(),
                reason: error.to_string(),
            }
            .into()),
        }
    }

    /// Every board, sorted by file name, with the reason for one that cannot be read.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the boards directory cannot be listed.
    pub fn all_boards(&self) -> Result<Vec<ListedBoard>, StoreError> {
        let mut boards = Vec::new();
        for sid in self.board_sids()? {
            match self.load(&sid) {
                Ok(board) => boards.push((sid, Ok(board))),
                // Deleted since the listing.
                Err(LoadError::NoBoard { .. }) => {}
                Err(LoadError::Unreadable(unreadable)) => boards.push((sid, Err(unreadable))),
            }
        }
        Ok(boards)
    }

    /// Every board that can be read. One that cannot is left to the requests about its own
    /// session.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the boards directory cannot be listed.
    pub fn boards(&self) -> Result<Vec<(String, Board)>, StoreError> {
        Ok(self
            .all_boards()?
            .into_iter()
            .filter_map(|(sid, board)| board.ok().map(|board| (sid, board)))
            .collect())
    }

    /// Writes the session's board durably.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the boards directory cannot be created or the file written.
    pub fn save(&self, sid: &str, board: &Board) -> Result<(), StoreError> {
        let directory = self.boards_dir();
        fs::create_dir_all(&directory)
            .map_err(|error| StoreError::new("create", &directory, error))?;
        let file = self.board_file(sid);
        write_durably(&file, &to_file_text(board))
            .map_err(|error| StoreError::new("write", &file, error))
    }

    /// A number greater than every one given out before, for all boards alike and across
    /// restarts.
    ///
    /// It orders writes and tells inputs apart where the stored times, which have a resolution of
    /// one second, cannot.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the first call cannot list the boards directory.
    pub fn next_seq(&self) -> Result<i64, StoreError> {
        let counter = if let Some(counter) = self.sequence.get() {
            counter
        } else {
            let highest = self.highest_stored_seq()?;
            self.sequence.get_or_init(|| AtomicI64::new(highest))
        };
        Ok(counter.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// Marks the board as the one written to last, and returns the number that says so.
    ///
    /// # Errors
    ///
    /// See [`Store::next_seq`].
    pub fn touch(&self, board: &mut Board) -> Result<i64, StoreError> {
        let seq = self.next_seq()?;
        board.set_seq(seq);
        Ok(seq)
    }

    /// Whether the session's Claude Code runs right now.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when its lifeline file cannot be opened or locked for another
    /// reason than being missing or locked.
    pub fn is_live(&self, sid: &str) -> Result<bool, StoreError> {
        let lifeline = self.lifeline_file(sid);
        lifeline::is_live(&lifeline).map_err(|error| StoreError::new("probe", &lifeline, error))
    }

    /// Removes the temporary files of writes that a crash interrupted, whose boards kept the
    /// content from before.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the boards directory cannot be listed or a file removed.
    pub fn remove_unfinished_writes(&self) -> Result<(), StoreError> {
        let suffix = format!(".{UNFINISHED_EXTENSION}");
        for name in self.file_names_ending_with(&suffix)? {
            remove_if_present(&self.boards_dir().join(name))?;
        }
        Ok(())
    }

    /// Ends the session's lifeline by removing its file, which makes the session not live at once
    /// and ends the process that holds it. A lifeline that is not there is not an error.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the file is there and cannot be removed.
    pub fn end_lifeline(&self, sid: &str) -> Result<(), StoreError> {
        remove_if_present(&self.lifeline_file(sid))
    }

    /// Deletes the session's board with its lifeline. Either that is not there is not an error.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when a file is there and cannot be removed.
    pub fn delete_board(&self, sid: &str) -> Result<(), StoreError> {
        remove_if_present(&self.board_file(sid))?;
        self.end_lifeline(sid)
    }

    /// Removes every board that was last written more than `max_age` ago, with its lifeline file.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the boards directory cannot be listed or a file removed.
    pub fn remove_boards_older_than(&self, max_age: Duration) -> Result<(), StoreError> {
        for sid in self.board_sids()? {
            let file = self.board_file(&sid);
            let modified = match fs::metadata(&file).and_then(|metadata| metadata.modified()) {
                Ok(modified) => modified,
                // Deleted since the listing.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(StoreError::new("inspect", &file, error)),
            };
            let age = SystemTime::now()
                .duration_since(modified)
                .unwrap_or_default();
            if age > max_age {
                self.delete_board(&sid)?;
            }
        }
        Ok(())
    }

    /// Removes the boards that hold nothing, are not linked and are not live, with their
    /// lifeline files: leftovers no session will come back to. A board that cannot be read, or
    /// whose lifeline cannot be probed, is kept. A failure is logged and never stops the rest.
    pub fn remove_bare_boards(&self) {
        let boards = match self.all_boards() {
            Ok(boards) => boards,
            Err(error) => {
                tracing::warn!("cannot look for bare boards: {error}");
                return;
            }
        };
        for (sid, board) in boards {
            let Ok(board) = board else { continue };
            if !board.is_bare() || board.link().is_some() || self.is_live(&sid).unwrap_or(true) {
                continue;
            }
            if let Err(error) = self.delete_board(&sid) {
                tracing::warn!("cannot remove the bare board of session {sid}: {error}");
            }
        }
    }

    fn highest_stored_seq(&self) -> Result<i64, StoreError> {
        Ok(self
            .board_sids()?
            .iter()
            .map(|sid| stored_seq(&self.board_file(sid)))
            .max()
            .unwrap_or(0))
    }

    /// The ids of all board files, sorted.
    fn board_sids(&self) -> Result<Vec<String>, StoreError> {
        let mut sids: Vec<String> = self
            .file_names_ending_with(BOARD_SUFFIX)?
            .into_iter()
            .filter_map(|name| name.strip_suffix(BOARD_SUFFIX).map(str::to_owned))
            .collect();
        sids.sort();
        Ok(sids)
    }

    /// The names of the files in the boards directory that end in `suffix`, unordered. A boards
    /// directory that does not exist yet holds none.
    fn file_names_ending_with(&self, suffix: &str) -> Result<Vec<String>, StoreError> {
        let directory = self.boards_dir();
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(StoreError::new("list", &directory, error)),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| StoreError::new("list", &directory, error))?;
            if let Ok(name) = entry.file_name().into_string()
                && name.ends_with(suffix)
            {
                names.push(name);
            }
        }
        Ok(names)
    }
}

fn remove_if_present(file: &Path) -> Result<(), StoreError> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(StoreError::new("remove", file, error))
        }
        _ => Ok(()),
    }
}

fn read_board(file: &Path) -> Result<Board, ReadError> {
    let document: Value = serde_json::from_str(&fs::read_to_string(file)?)?;
    let version = format_version(&document)?;
    let mut board = Board::from_value(document)?;
    upgrade(&mut board, version);
    Ok(board)
}

/// The number a board file holds, 0 for one that cannot be read, however it is otherwise broken.
fn stored_seq(file: &Path) -> i64 {
    fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|document| document.get("seq").and_then(Value::as_i64))
        .unwrap_or(0)
}

/// Replaces the file with the text such that a crash, of the server or of the machine, leaves
/// either the old file or the new one, and the new one once this returns.
///
/// The text goes to a temporary file beside it first, which a crash may leave behind.
pub(crate) fn write_durably(file: &Path, text: &str) -> io::Result<()> {
    let tmp = file.with_extension(UNFINISHED_EXTENSION);
    let mut out = File::create(&tmp)?;
    out.write_all(text.as_bytes())?;
    out.flush()?;
    out.sync_all()?;
    drop(out);
    fs::rename(&tmp, file)?;
    let directory = file.parent().unwrap_or_else(|| Path::new("."));
    File::open(directory)?.sync_all()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::board::Link;

    fn store() -> (TempDir, Store) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = Store::new(directory.path());
        fs::create_dir(store.boards_dir()).expect("boards directory");
        (directory, store)
    }

    fn put(store: &Store, sid: &str, text: &str) {
        fs::write(store.board_file(sid), text).expect("board file");
    }

    fn put_json(store: &Store, sid: &str, value: &Value) {
        put(store, sid, &to_file_text(value));
    }

    fn reason(store: &Store, sid: &str) -> String {
        match store.load(sid) {
            Err(LoadError::Unreadable(unreadable)) => {
                assert_eq!(unreadable.sid, sid);
                unreadable.reason
            }
            other => panic!("expected an unreadable board, got {other:?}"),
        }
    }

    fn leftovers(store: &Store) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(store.boards_dir())
            .expect("boards directory")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .into_string()
                    .expect("UTF-8")
            })
            .collect();
        names.sort();
        names
    }

    const DAY: Duration = Duration::from_hours(24);

    fn age(file: &Path, by: Duration) {
        File::options()
            .write(true)
            .open(file)
            .expect("file")
            .set_modified(SystemTime::now() - by)
            .expect("modification time");
    }

    #[test]
    fn unfinished_writes_are_removed_and_boards_are_not() {
        let (_directory, store) = store();
        put(&store, "kept", "{}");
        fs::write(store.boards_dir().join("kept.tmp"), "{").expect("leftover");
        fs::write(store.boards_dir().join("other.tmp"), "").expect("leftover");

        store.remove_unfinished_writes().expect("removed");

        assert_eq!(leftovers(&store), ["kept.json"]);
    }

    #[test]
    fn only_boards_older_than_the_age_are_removed_with_their_lifelines() {
        let (directory, store) = store();
        fs::create_dir(directory.path().join("lifelines")).expect("lifelines directory");
        for sid in ["old", "recent"] {
            put(&store, sid, "{}");
            fs::write(store.lifeline_file(sid), "").expect("lifeline");
        }
        put(&store, "old.v2", "{}");
        age(&store.board_file("old"), DAY * 31);
        age(&store.board_file("recent"), DAY * 29);

        store.remove_boards_older_than(DAY * 30).expect("removed");

        assert_eq!(leftovers(&store), ["old.v2.json", "recent.json"]);
        assert!(!store.lifeline_file("old").exists());
        assert!(store.lifeline_file("recent").exists());
    }

    #[test]
    fn only_bare_boards_that_are_not_linked_or_live_are_removed_with_their_lifelines() {
        let (directory, store) = store();
        with_lifelines(&store);
        let bare = json!({"version": BOARD_VERSION, "session": {"archived": false}, "items": {}});
        for sid in ["gone", "gone-with-lifeline", "linked", "live", "unprobed"] {
            put_json(&store, sid, &bare);
        }
        let mut linked = Board::from_value(bare.clone()).expect("a board");
        linked.set_link(&Link {
            name: "n".to_owned(),
            program_pid: 1,
            location: "host".to_owned(),
            cwd: "/".to_owned(),
        });
        store.save("linked", &linked).expect("saved");
        put_json(
            &store,
            "titled",
            &json!({"version": BOARD_VERSION, "session": {"title": "T"}}),
        );
        put_json(
            &store,
            "with-item",
            &json!({"version": BOARD_VERSION, "items": {"1": {"text": "x"}}}),
        );
        put(&store, "unreadable", "{ not json");
        put_json(&store, "newer", &json!({"version": BOARD_VERSION + 1}));

        fs::write(store.lifeline_file("gone-with-lifeline"), "").expect("lifeline");
        let holder = File::create(store.lifeline_file("live")).expect("lifeline");
        rustix::fs::flock(
            &holder,
            rustix::fs::FlockOperation::NonBlockingLockExclusive,
        )
        .expect("lock");
        std::os::unix::fs::symlink("unprobed", store.lifeline_file("unprobed"))
            .expect("a lifeline that is its own link");
        fs::write(store.lifeline_file("linked"), "").expect("lifeline");

        store.remove_bare_boards();

        assert_eq!(
            leftovers(&store),
            [
                "linked.json",
                "live.json",
                "newer.json",
                "titled.json",
                "unprobed.json",
                "unreadable.json",
                "with-item.json"
            ]
        );
        let mut lifelines: Vec<_> = fs::read_dir(directory.path().join("lifelines"))
            .expect("lifelines directory")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        lifelines.sort();
        assert_eq!(lifelines, ["linked", "live", "unprobed"]);
    }

    #[test]
    fn a_missing_boards_directory_has_nothing_to_remove() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = Store::new(directory.path());

        store.remove_unfinished_writes().expect("nothing to remove");
        store
            .remove_boards_older_than(Duration::ZERO)
            .expect("nothing to remove");
    }

    fn top_level_keys(board: &Board) -> Vec<String> {
        serde_json::to_value(board)
            .expect("serializes")
            .as_object()
            .expect("object")
            .keys()
            .cloned()
            .collect()
    }

    fn unversioned() -> Value {
        json!({
            "session": {"title": "S"},
            "items": {
                "a": {"kind": "decision", "user": {"answer": "A"}},
                "b": {"kind": "action", "seq": 4, "user": "x"},
                "c": {"kind": "note", "user": {"done": true, "seq": 7}},
            },
        })
    }

    #[test]
    fn an_unversioned_board_is_numbered_and_given_its_deliveries() {
        let (_directory, store) = store();
        put_json(&store, "s", &unversioned());

        let board = store.load("s").expect("readable");

        assert_eq!(
            serde_json::to_value(&board).expect("serializes"),
            json!({
                "session": {"title": "S"},
                "items": {
                    "a": {"kind": "decision", "user": {"answer": "A", "seq": 0}, "seq": 0},
                    "b": {"kind": "action", "seq": 4, "user": "x"},
                    "c": {"kind": "note", "user": {"done": true, "seq": 7}, "seq": 0},
                },
                "seq": 0,
                "deliveries": {},
                "version": 1,
            })
        );
        assert_eq!(
            top_level_keys(&board),
            ["session", "items", "seq", "deliveries", "version"]
        );
    }

    #[test]
    fn a_version_zero_board_is_upgraded_in_place() {
        let (_directory, store) = store();
        put_json(
            &store,
            "s",
            &json!({"version": 0, "session": {}, "items": {}, "tail": 1}),
        );
        let board = store.load("s").expect("readable");
        assert_eq!(
            top_level_keys(&board),
            ["version", "session", "items", "tail", "seq", "deliveries"]
        );
        assert_eq!(board.get("version"), Some(&json!(1)));
    }

    #[test]
    fn a_current_board_is_read_as_it_is() {
        let (_directory, store) = store();
        let current = json!({
            "version": 1, "seq": 3, "session": {}, "items": {"a": {"kind": "note"}}, "deliveries": {"a": {}},
        });
        put_json(&store, "s", &current);
        let board = store.load("s").expect("readable");
        assert_eq!(serde_json::to_value(&board).expect("serializes"), current);
    }

    #[test]
    fn reading_does_not_write_the_upgrade_back() {
        let (_directory, store) = store();
        put_json(&store, "s", &unversioned());
        let before = fs::read(store.board_file("s")).expect("file");

        store.load("s").expect("readable");
        store.all_boards().expect("listed");

        assert_eq!(fs::read(store.board_file("s")).expect("file"), before);
        assert_eq!(leftovers(&store), ["s.json"]);
    }

    #[test]
    fn a_session_without_a_board_has_none_yet() {
        let (_directory, store) = store();
        let error = store.load("s").expect_err("no board");
        assert!(matches!(&error, LoadError::NoBoard { sid } if sid == "s"));
        assert_eq!(
            error.to_string(),
            "session s has no board yet; create it with `session-board session`"
        );
        let bare = Store::new(store.state_dir().join("absent"));
        assert!(matches!(bare.load("s"), Err(LoadError::NoBoard { .. })));
    }

    #[test]
    fn a_format_version_that_is_none_is_unreadable() {
        let (_directory, store) = store();
        let cases = [
            (json!("1"), "'1'"),
            (json!(null), "None"),
            (json!(true), "True"),
            (json!(false), "False"),
            (json!(1.0), "1.0"),
            (json!(1.5), "1.5"),
            (json!(-1), "-1"),
            (json!([1]), "[1]"),
            (json!({"v": 1}), "{'v': 1}"),
            (json!("it's"), r#""it's""#),
        ];
        for (version, repr) in cases {
            put_json(
                &store,
                "s",
                &json!({"version": version, "session": {}, "items": {}}),
            );
            assert_eq!(
                reason(&store, "s"),
                format!("its format version {repr} is no format version")
            );
        }
    }

    #[test]
    fn a_newer_format_version_is_unreadable() {
        let (_directory, store) = store();
        for version in [2_u64, 7, 4_000_000_000_000] {
            put_json(
                &store,
                "s",
                &json!({"version": version, "session": {}, "items": {}}),
            );
            assert_eq!(
                reason(&store, "s"),
                format!(
                    "it is in format version {version}, and this board server reads versions up to 1 only: a newer board server wrote it"
                )
            );
        }
    }

    #[test]
    fn the_format_version_is_checked_before_the_shape() {
        let (_directory, store) = store();
        put_json(&store, "s", &json!({"version": "x"}));
        assert_eq!(
            reason(&store, "s"),
            "its format version 'x' is no format version"
        );
    }

    #[test]
    fn a_document_that_is_no_session_board_is_unreadable() {
        let (_directory, store) = store();
        for document in [
            json!([]),
            json!(null),
            json!("board"),
            json!({"version": 1}),
            json!({"session": {}}),
            json!({"items": {}}),
            json!({"session": [], "items": {}}),
            json!({"session": {}, "items": []}),
            json!({"session": {}, "items": {"a": 1}}),
        ] {
            put_json(&store, "s", &document);
            assert_eq!(
                reason(&store, "s"),
                "it holds no session board",
                "{document}"
            );
        }
    }

    #[test]
    fn a_file_that_is_no_json_or_cannot_be_read_is_unreadable() {
        let (_directory, store) = store();
        for text in ["", "{", "not json", "{\"session\": {}} trailing"] {
            put(&store, "s", text);
            assert_ne!(reason(&store, "s"), "", "{text:?}");
        }
        fs::write(store.board_file("s"), [0xff, 0xfe]).expect("file");
        assert_ne!(reason(&store, "s"), "");
        fs::remove_file(store.board_file("s")).expect("remove");
        fs::create_dir(store.board_file("s")).expect("directory");
        assert_ne!(reason(&store, "s"), "");
    }

    #[test]
    fn an_unreadable_board_says_which_session_it_belongs_to() {
        let (_directory, store) = store();
        put(&store, "s", "{");
        let error = store.load("s").expect_err("unreadable");
        assert!(
            error
                .to_string()
                .starts_with("the board of session s could not be read: "),
            "{error}"
        );
    }

    #[test]
    fn boards_are_listed_by_file_name_with_the_unreadable_ones() {
        let (_directory, store) = store();
        put_json(&store, "b", &json!({"session": {}, "items": {}}));
        put(&store, "c", "{");
        put_json(&store, "a", &json!({"session": {}, "items": {}}));
        fs::write(store.boards_dir().join("d.tmp"), "ignored").expect("file");
        fs::write(store.boards_dir().join("e.txt"), "ignored").expect("file");

        let listed = store.all_boards().expect("listed");
        let summary: Vec<_> = listed
            .iter()
            .map(|(sid, board)| (sid.as_str(), board.is_ok()))
            .collect();
        assert_eq!(summary, [("a", true), ("b", true), ("c", false)]);
        let readable: Vec<_> = store
            .boards()
            .expect("listed")
            .into_iter()
            .map(|(sid, _)| sid)
            .collect();
        assert_eq!(readable, ["a", "b"]);
    }

    #[test]
    fn no_boards_directory_lists_no_boards() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = Store::new(directory.path());
        assert_eq!(store.all_boards().expect("listed").len(), 0);
        assert_eq!(store.boards().expect("listed").len(), 0);
    }

    #[test]
    fn saving_writes_the_python_text_and_leaves_no_temporary_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = Store::new(directory.path());
        let value = json!({
            "version": 1, "seq": 2, "session": {"title": "Zażółć"}, "items": {}, "deliveries": {},
        });
        let board = Board::from_value(value.clone()).expect("board");

        store.save("s", &board).expect("saved");
        assert_eq!(
            fs::read_to_string(store.board_file("s")).expect("file"),
            to_file_text(&value)
        );
        assert_eq!(leftovers(&store), ["s.json"]);

        let mut next = board.clone();
        next.set_seq(3);
        store.save("s", &next).expect("saved again");
        assert_eq!(store.load("s").expect("readable").seq(), 3);
        assert_eq!(leftovers(&store), ["s.json"]);
    }

    #[test]
    fn saving_an_upgraded_board_writes_the_current_version() {
        let (_directory, store) = store();
        put_json(&store, "s", &unversioned());

        let board = store.load("s").expect("readable");
        store.save("s", &board).expect("saved");

        let written: Value =
            serde_json::from_str(&fs::read_to_string(store.board_file("s")).expect("file"))
                .expect("JSON");
        assert_eq!(written["version"], 1);
        assert_eq!(written["deliveries"], json!({}));
    }

    #[test]
    fn a_dotted_session_id_gets_its_temporary_file_beside_it() {
        let (_directory, store) = store();
        let tmp = store.board_file("a.b").with_extension("tmp");
        assert_eq!(
            tmp.file_name().and_then(|name| name.to_str()),
            Some("a.b.tmp")
        );
        let board = Board::from_value(json!({"session": {}, "items": {}})).expect("board");
        store.save("a.b", &board).expect("saved");
        assert_eq!(leftovers(&store), ["a.b.json"]);
    }

    #[test]
    fn the_sequence_starts_above_every_board_and_counts_unreadable_ones_as_zero() {
        let (_directory, store) = store();
        put_json(&store, "a", &json!({"seq": 5, "session": {}, "items": {}}));
        put_json(&store, "b", &json!({"seq": 9, "session": {}, "items": {}}));
        put(&store, "broken", "{");
        put_json(&store, "list", &json!([{"seq": 99}]));
        put_json(
            &store,
            "text",
            &json!({"seq": "99", "session": {}, "items": {}}),
        );
        put_json(&store, "unnumbered", &json!({"session": {}, "items": {}}));

        assert_eq!(store.next_seq().expect("number"), 10);
        assert_eq!(store.next_seq().expect("number"), 11);
    }

    #[test]
    fn a_board_without_a_session_still_counts_for_the_sequence() {
        let (_directory, store) = store();
        put_json(&store, "odd", &json!({"seq": 20}));
        assert_eq!(store.next_seq().expect("number"), 21);
    }

    #[test]
    fn the_sequence_is_shared_by_all_boards_and_taken_once_from_disk() {
        let (_directory, store) = store();
        put_json(&store, "a", &json!({"seq": 2, "session": {}, "items": {}}));
        assert_eq!(store.next_seq().expect("number"), 3);

        put_json(
            &store,
            "late",
            &json!({"seq": 50, "session": {}, "items": {}}),
        );
        assert_eq!(store.next_seq().expect("number"), 4);

        let restarted = Store::new(store.state_dir());
        assert_eq!(restarted.next_seq().expect("number"), 51);
    }

    #[test]
    fn the_sequence_of_no_boards_starts_at_one() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = Store::new(directory.path());
        assert_eq!(store.next_seq().expect("number"), 1);
    }

    #[test]
    fn touching_a_board_numbers_it() {
        let (_directory, store) = store();
        put_json(&store, "a", &json!({"seq": 7, "session": {}, "items": {}}));
        let mut board = Board::from_value(json!({"session": {}, "items": {}})).expect("board");

        assert_eq!(store.touch(&mut board).expect("number"), 8);
        assert_eq!(board.seq(), 8);
        assert_eq!(store.touch(&mut board).expect("number"), 9);
        assert_eq!(board.seq(), 9);
    }

    #[test]
    fn a_read_modify_write_keeps_unknown_fields_and_the_order_of_every_key() {
        let (_directory, store) = store();
        let mut document = json!({
            "x-first": {"b": 1, "a": [1, {"z": 0, "y": 1}]},
            "version": 1,
            "seq": 4,
            "x-between": null,
            "session": {
                "zz": 1,
                "title": "T",
                "x-session": {"k": [true]},
                "updatedAt": "2026-12-15T10:00:00Z",
                "yy": "ż",
            },
            "items": {
                "i2": {"u1": 0, "status": "open", "kind": "action", "x-item": [], "seq": 2, "u2": null},
                "i1": {
                    "p": 1,
                    "kind": "decision",
                    "user": {"x-user": 1, "answer": "A", "seq": 3, "at": "2026-12-15T09:00:00Z"},
                    "q": {"n": {"m": 1}},
                    "updatedAt": "2026-12-15T09:00:00Z",
                    "seq": 5,
                    "status": "open",
                },
            },
            "deliveries": {"i1": {"ref": 3, "count": 1, "watcher": "w", "confirmed": false, "x-del": 1}},
            "watcher": {"id": "w"},
            "superseded": ["old"],
            "x-last": 1.5,
        });
        put_json(&store, "s", &document);

        let mut board = store.load("s").expect("readable");
        board.set_seq(9);
        board.session_mut().set_updated_at("2026-12-15T11:00:00Z");
        board.item_mut("i2").expect("item").set_status("done");
        let mut item = board.item_mut("i1").expect("item");
        item.set_updated_at("2026-12-15T11:00:00Z");
        item.set_seq(9);
        store.save("s", &board).expect("saved");

        for (pointer, value) in [
            ("/seq", json!(9)),
            ("/session/updatedAt", json!("2026-12-15T11:00:00Z")),
            ("/items/i2/status", json!("done")),
            ("/items/i1/updatedAt", json!("2026-12-15T11:00:00Z")),
            ("/items/i1/seq", json!(9)),
        ] {
            *document.pointer_mut(pointer).expect("field exists") = value;
        }
        // The text, not the parsed value, says whether every key kept its place.
        assert_eq!(
            fs::read_to_string(store.board_file("s")).expect("file"),
            to_file_text(&document)
        );
    }

    #[test]
    fn a_field_a_setter_adds_goes_after_the_fields_the_object_has() {
        let (_directory, store) = store();
        put_json(
            &store,
            "s",
            &json!({"version": 1, "session": {"b": 1}, "items": {"i": {"y": 1, "x": 2}}}),
        );
        let mut board = store.load("s").expect("readable");
        board.session_mut().set_updated_at("now");
        board.item_mut("i").expect("item").set_seq(1);
        store.save("s", &board).expect("saved");

        assert_eq!(
            fs::read_to_string(store.board_file("s")).expect("file"),
            to_file_text(&json!({
                "version": 1,
                "session": {"b": 1, "updatedAt": "now"},
                "items": {"i": {"y": 1, "x": 2, "seq": 1}},
            }))
        );
    }

    #[test]
    fn saving_without_changes_gives_back_the_same_bytes() {
        let (_directory, store) = store();
        let original = to_file_text(&json!({
            "z": 1, "version": 1, "seq": 1, "session": {"b": 1, "a": 2}, "items": {"x": {"k": 1, "j": 2}},
            "deliveries": {}, "a": 3,
        }));
        put(&store, "s", &original);

        let board = store.load("s").expect("readable");
        store.save("s", &board).expect("saved");

        assert_eq!(
            fs::read_to_string(store.board_file("s")).expect("file"),
            original
        );
    }

    #[test]
    fn lifelines_live_beside_the_boards() {
        let (_directory, store) = store();
        let lifelines = store.state_dir().join("lifelines");
        fs::create_dir(&lifelines).expect("lifelines directory");
        assert_eq!(store.lifeline_file("s"), lifelines.join("s"));
        assert!(!store.is_live("s").expect("probe"));

        let holder = File::create(store.lifeline_file("s")).expect("lifeline");
        rustix::fs::flock(
            &holder,
            rustix::fs::FlockOperation::NonBlockingLockExclusive,
        )
        .expect("lock");
        assert!(store.is_live("s").expect("probe"));
    }

    fn with_lifelines(store: &Store) {
        fs::create_dir(store.state_dir().join("lifelines")).expect("lifelines directory");
    }

    #[test]
    fn ending_a_held_lifeline_removes_its_file_and_the_session_is_not_live() {
        let (_directory, store) = store();
        with_lifelines(&store);
        let holder = File::create(store.lifeline_file("s")).expect("lifeline");
        rustix::fs::flock(
            &holder,
            rustix::fs::FlockOperation::NonBlockingLockExclusive,
        )
        .expect("lock");
        assert!(store.is_live("s").expect("probe"));

        store.end_lifeline("s").expect("ended");

        assert!(!store.lifeline_file("s").exists());
        assert!(!store.is_live("s").expect("probe"));
    }

    #[test]
    fn ending_a_lifeline_that_is_not_held_removes_its_file() {
        let (_directory, store) = store();
        with_lifelines(&store);
        fs::write(store.lifeline_file("s"), "").expect("lifeline");

        store.end_lifeline("s").expect("ended");

        assert!(!store.lifeline_file("s").exists());
    }

    #[test]
    fn ending_a_lifeline_that_is_not_there_is_no_error() {
        let (_directory, store) = store();
        with_lifelines(&store);
        store.end_lifeline("s").expect("no lifeline");

        fs::remove_dir(store.state_dir().join("lifelines")).expect("remove directory");
        store.end_lifeline("s").expect("no lifelines directory");
    }

    #[test]
    fn deleting_a_board_removes_it_with_its_lifeline_and_leaves_other_sessions() {
        let (_directory, store) = store();
        with_lifelines(&store);
        for sid in ["gone", "kept"] {
            put(&store, sid, "{}");
            fs::write(store.lifeline_file(sid), "").expect("lifeline");
        }

        store.delete_board("gone").expect("deleted");

        assert!(!store.board_file("gone").exists());
        assert!(!store.lifeline_file("gone").exists());
        assert!(store.board_file("kept").exists());
        assert!(store.lifeline_file("kept").exists());
    }

    #[test]
    fn deleting_a_board_that_is_not_there_is_no_error() {
        let (_directory, store) = store();
        store.delete_board("s").expect("nothing to delete");

        with_lifelines(&store);
        fs::write(store.lifeline_file("s"), "").expect("lifeline");
        store.delete_board("s").expect("only a lifeline");
        assert!(!store.lifeline_file("s").exists());
    }

    #[test]
    fn a_lifeline_that_cannot_be_probed_is_an_error() {
        let (_directory, store) = store();
        fs::write(store.state_dir().join("lifelines"), "").expect("file");

        let error = store.is_live("s").expect_err("lifelines is no directory");
        assert!(error.to_string().starts_with("cannot probe "), "{error}");
    }
}
