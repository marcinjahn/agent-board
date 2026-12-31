//! The event log that measures how the user's input reaches the sessions.
//!
//! One JSON object per line in `events.jsonl`, rotated to `events.jsonl.1` when it would grow past
//! [`ROTATE_AFTER_BYTES`].

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use serde_json::{Map, Value};

use crate::json::to_compact_text;
use crate::time::format_millis;

/// How large the log may grow before it is moved aside.
pub const ROTATE_AFTER_BYTES: u64 = 4 * 1024 * 1024;

const LOG: &str = "events.jsonl";
const PREVIOUS_LOG: &str = "events.jsonl.1";

/// An event as read back from the log.
pub type Event = Map<String, Value>;

/// An event about a write to a board, to be recorded once the board is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingEvent {
    name: &'static str,
    fields: Vec<(&'static str, Value)>,
}

impl PendingEvent {
    #[must_use]
    pub fn new(
        name: &'static str,
        fields: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> Self {
        Self {
            name,
            fields: fields.into_iter().collect(),
        }
    }

    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The fields in the order they are recorded in.
    #[must_use]
    pub fn fields(&self) -> &[(&'static str, Value)] {
        &self.fields
    }
}

/// The events of a write to a board, in the order they are to be recorded.
///
/// An operation on a board returns them rather than recording them, so that its caller records
/// them only after it saved the board: an event must never tell of a write that did not happen.
#[derive(Debug, Clone, Default, PartialEq)]
#[must_use = "the events must be recorded once the board is saved"]
pub struct PendingEvents(Vec<PendingEvent>);

impl PendingEvents {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    pub fn push(&mut self, event: PendingEvent) {
        self.0.push(event);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, PendingEvent> {
        self.0.iter()
    }

    /// Records every event, in order, as having happened at `at`.
    pub fn record(self, log: &EventLog, at: Timestamp) {
        for event in self.0 {
            log.record(at, event.name, event.fields);
        }
    }
}

impl From<PendingEvent> for PendingEvents {
    fn from(event: PendingEvent) -> Self {
        Self(vec![event])
    }
}

impl FromIterator<PendingEvent> for PendingEvents {
    fn from_iter<I: IntoIterator<Item = PendingEvent>>(events: I) -> Self {
        Self(events.into_iter().collect())
    }
}

impl Extend<PendingEvent> for PendingEvents {
    fn extend<I: IntoIterator<Item = PendingEvent>>(&mut self, events: I) {
        self.0.extend(events);
    }
}

impl IntoIterator for PendingEvents {
    type Item = PendingEvent;
    type IntoIter = std::vec::IntoIter<PendingEvent>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a PendingEvents {
    type Item = &'a PendingEvent;
    type IntoIter = std::slice::Iter<'a, PendingEvent>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[derive(Debug, thiserror::Error)]
#[error("cannot read {}: {source}", path.display())]
pub struct ReadError {
    path: PathBuf,
    #[source]
    source: io::Error,
}

#[derive(Debug)]
pub struct EventLog {
    state_dir: PathBuf,
    log: PathBuf,
    previous_log: PathBuf,
    rotate_after_bytes: u64,
    /// Serialises the rotation and the append, which must not interleave between threads.
    writer: Mutex<()>,
}

impl EventLog {
    #[must_use]
    pub fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self::rotating_after(state_dir, ROTATE_AFTER_BYTES)
    }

    /// A log that rotates once a line would take the file past `rotate_after_bytes`.
    #[must_use]
    pub fn rotating_after(state_dir: impl Into<PathBuf>, rotate_after_bytes: u64) -> Self {
        let state_dir = state_dir.into();
        Self {
            log: state_dir.join(LOG),
            previous_log: state_dir.join(PREVIOUS_LOG),
            state_dir,
            rotate_after_bytes,
            writer: Mutex::new(()),
        }
    }

    /// Appends an event that happened at `at`: its `name`, then `fields` in the order given.
    ///
    /// An event that is about an item names it by `session`, `item` and `ref`, the reference of the
    /// input the user handed back or requested, so every later event about the same input can be
    /// matched to it.
    ///
    /// The log only measures, so a failure to write it is logged and the request it describes goes
    /// through regardless.
    pub fn record<'a>(
        &self,
        at: Timestamp,
        name: &str,
        fields: impl IntoIterator<Item = (&'a str, Value)>,
    ) {
        let mut event = Event::new();
        event.insert("at".to_owned(), format_millis(at).into());
        event.insert("event".to_owned(), name.into());
        event.extend(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value)),
        );
        let line = format!("{}\n", to_compact_text(&event));

        let _writing = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = self.append(&line) {
            tracing::warn!("cannot write {}: {error}", self.log.display());
        }
    }

    /// Every event in the log, the older generation first, in the order they were written. Lines
    /// that are not JSON objects are skipped. A log that does not exist holds no events.
    ///
    /// # Errors
    ///
    /// Returns [`ReadError`] when a log file exists but cannot be read.
    pub fn recorded_events(&self) -> Result<Vec<Event>, ReadError> {
        let mut events = Vec::new();
        for path in [&self.previous_log, &self.log] {
            let text = match fs::read_to_string(path) {
                Ok(text) => text,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => {
                    return Err(ReadError {
                        path: path.clone(),
                        source,
                    });
                }
            };
            events.extend(
                text.lines()
                    .filter_map(|line| match serde_json::from_str(line) {
                        Ok(Value::Object(event)) => Some(event),
                        _ => None,
                    }),
            );
        }
        Ok(events)
    }

    fn append(&self, line: &str) -> io::Result<()> {
        fs::create_dir_all(&self.state_dir)?;
        let line_bytes = u64::try_from(line.len()).unwrap_or(u64::MAX);
        if let Ok(log) = fs::metadata(&self.log)
            && log.len().saturating_add(line_bytes) > self.rotate_after_bytes
        {
            fs::rename(&self.log, &self.previous_log)?;
        }
        OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.log)?
            .write_all(line.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::json;
    use tempfile::TempDir;
    use tracing_subscriber::fmt::MakeWriter;

    use super::*;

    fn at() -> Timestamp {
        Timestamp::new(1_765_782_345, 123_900_000).expect("in range")
    }

    fn log_in(directory: &TempDir) -> EventLog {
        EventLog::new(directory.path())
    }

    fn lines(directory: &TempDir, file: &str) -> Vec<String> {
        fs::read_to_string(directory.path().join(file))
            .expect("log file")
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl MakeWriter<'_> for Captured {
        type Writer = Self;

        fn make_writer(&self) -> Self {
            self.clone()
        }
    }

    #[test]
    fn an_event_is_one_compact_line_with_its_keys_in_order() {
        let directory = TempDir::new().expect("directory");
        let log = log_in(&directory);

        log.record(
            at(),
            "handed_back",
            [
                ("session", json!("s-1")),
                ("item", json!(3)),
                ("ref", json!(12)),
                ("kind", json!("task")),
                ("by", json!("zażółć \"q\"")),
            ],
        );
        log.record(
            at(),
            "deploy_requested",
            [
                ("url", json!("https://example.com/x")),
                ("outcome", json!("refused")),
                ("status", json!(400)),
                ("error", json!("nope")),
            ],
        );

        assert_eq!(
            fs::read_to_string(directory.path().join("events.jsonl")).expect("log"),
            concat!(
                r#"{"at":"2025-12-15T07:05:45.123Z","event":"handed_back","session":"s-1","item":3,"ref":12,"kind":"task","by":"zażółć \"q\""}"#,
                "\n",
                r#"{"at":"2025-12-15T07:05:45.123Z","event":"deploy_requested","url":"https://example.com/x","outcome":"refused","status":400,"error":"nope"}"#,
                "\n",
            )
        );
    }

    #[test]
    fn the_state_directory_is_created_when_missing() {
        let directory = TempDir::new().expect("directory");
        let nested = directory.path().join("a").join("b");
        EventLog::new(&nested).record(at(), "confirmed", []);

        assert!(nested.join("events.jsonl").is_file());
    }

    #[test]
    fn a_full_log_moves_aside_replacing_the_previous_generation() {
        let directory = TempDir::new().expect("directory");
        let first =
            to_compact_text(&json!({"at": "2025-12-15T07:05:45.123Z", "event": "a"})) + "\n";
        let log = EventLog::rotating_after(directory.path(), 2 * first.len() as u64);

        log.record(at(), "a", []);
        log.record(at(), "a", []);
        assert_eq!(lines(&directory, "events.jsonl").len(), 2);
        assert!(!directory.path().join("events.jsonl.1").exists());

        log.record(at(), "b", []);
        assert_eq!(lines(&directory, "events.jsonl.1").len(), 2);
        assert_eq!(lines(&directory, "events.jsonl").len(), 1);

        log.record(at(), "c", []);
        log.record(at(), "d", []);
        assert!(lines(&directory, "events.jsonl.1")[0].contains(r#""event":"b""#));
        assert!(lines(&directory, "events.jsonl")[0].contains(r#""event":"d""#));
    }

    #[test]
    fn a_line_that_just_fits_does_not_rotate() {
        let directory = TempDir::new().expect("directory");
        let line = to_compact_text(&json!({"at": "2025-12-15T07:05:45.123Z", "event": "a"})) + "\n";
        let log = EventLog::rotating_after(directory.path(), 2 * line.len() as u64);

        log.record(at(), "a", []);
        log.record(at(), "a", []);

        assert!(!directory.path().join("events.jsonl.1").exists());
    }

    #[test]
    fn events_are_read_across_both_generations_skipping_bad_lines() {
        let directory = TempDir::new().expect("directory");
        fs::write(
            directory.path().join("events.jsonl.1"),
            "{\"event\": \"old\"}\nnot json\n",
        )
        .expect("previous generation");
        fs::write(
            directory.path().join("events.jsonl"),
            "[1, 2]\n\n\"text\"\n{\"event\": \"new\", \"n\": 1.5}\n{\"event\": \"truncated\"",
        )
        .expect("current generation");

        let events = log_in(&directory).recorded_events().expect("readable");

        assert_eq!(
            events.into_iter().map(Value::Object).collect::<Vec<_>>(),
            [json!({"event": "old"}), json!({"event": "new", "n": 1.5})]
        );
    }

    #[test]
    fn the_log_of_an_installed_board_is_read() {
        let directory = TempDir::new().expect("directory");
        // A space after every comma and colon, and everything outside ASCII escaped.
        fs::write(
            directory.path().join("events.jsonl"),
            "{\"at\": \"2025-12-15T07:05:45.123Z\", \"event\": \"handed_back\", \"by\": \"za\\u017c\\u00f3\\u0142\\u0107\"}\n",
        )
        .expect("log");

        let events = log_in(&directory).recorded_events().expect("readable");

        assert_eq!(
            events.into_iter().map(Value::Object).collect::<Vec<_>>(),
            [json!({"at": "2025-12-15T07:05:45.123Z", "event": "handed_back", "by": "zażółć"})]
        );
    }

    #[test]
    fn a_missing_log_holds_no_events() {
        let directory = TempDir::new().expect("directory");
        assert_eq!(
            log_in(&directory).recorded_events().expect("readable"),
            Vec::<Event>::new()
        );

        let only_previous = TempDir::new().expect("directory");
        fs::write(
            only_previous.path().join("events.jsonl.1"),
            "{\"event\": \"old\"}\n",
        )
        .expect("previous generation");
        assert_eq!(
            log_in(&only_previous)
                .recorded_events()
                .expect("readable")
                .len(),
            1
        );
    }

    #[test]
    fn a_log_that_cannot_be_read_is_an_error() {
        let directory = TempDir::new().expect("directory");
        fs::create_dir(directory.path().join("events.jsonl"))
            .expect("directory in place of the log");

        let error = log_in(&directory)
            .recorded_events()
            .expect_err("a directory");
        assert!(error.to_string().starts_with("cannot read "), "{error}");
    }

    #[test]
    fn pending_events_are_recorded_in_order() {
        let directory = TempDir::new().expect("directory");
        let log = log_in(&directory);
        let mut events: PendingEvents =
            PendingEvent::new("delivered", [("item", json!("a"))]).into();
        events.push(PendingEvent::new("confirmed", [("item", json!("b"))]));

        events.record(&log, at());

        assert_eq!(
            lines(&directory, "events.jsonl"),
            [
                r#"{"at":"2025-12-15T07:05:45.123Z","event":"delivered","item":"a"}"#,
                r#"{"at":"2025-12-15T07:05:45.123Z","event":"confirmed","item":"b"}"#,
            ]
        );
    }

    #[test]
    fn recorded_events_come_back_as_written() {
        let directory = TempDir::new().expect("directory");
        let log = log_in(&directory);
        log.record(
            at(),
            "session_started",
            [("session", json!("s")), ("pid", json!(7))],
        );

        let events = log.recorded_events().expect("readable");

        assert_eq!(
            Value::Object(events[0].clone()),
            json!({"at": "2025-12-15T07:05:45.123Z", "event": "session_started", "session": "s", "pid": 7})
        );
        let keys: Vec<_> = events[0].keys().collect();
        assert_eq!(keys, ["at", "event", "session", "pid"]);
    }

    #[test]
    fn a_write_failure_is_logged_and_not_reported_to_the_caller() {
        let directory = TempDir::new().expect("directory");
        fs::create_dir(directory.path().join("events.jsonl"))
            .expect("directory in place of the log");
        let log = log_in(&directory);
        let captured = Captured::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(captured.clone())
            .with_ansi(false)
            .finish();

        tracing::subscriber::with_default(subscriber, || log.record(at(), "confirmed", []));

        let output = String::from_utf8(captured.0.lock().expect("lock").clone()).expect("text");
        let path = directory.path().join("events.jsonl");
        assert!(output.contains("WARN"), "{output}");
        assert!(
            output.contains(&format!("cannot write {}: ", path.display())),
            "{output}"
        );
    }

    #[test]
    fn concurrent_writers_never_interleave_lines() {
        let directory = TempDir::new().expect("directory");
        let log = Arc::new(log_in(&directory));

        std::thread::scope(|scope| {
            for thread in 0..8 {
                let log = &log;
                scope.spawn(move || {
                    for n in 0..50 {
                        log.record(
                            at(),
                            "delivered",
                            [("thread", json!(thread)), ("n", json!(n))],
                        );
                    }
                });
            }
        });

        assert_eq!(log.recorded_events().expect("readable").len(), 400);
    }
}
