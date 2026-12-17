//! Recording a session's output with its sizes and timestamps.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Serialize;

use crate::Size;

const OUTPUT_FILE: &str = "output.bin";
const EVENTS_FILE: &str = "events.jsonl";

/// Writes a recording of one session into a directory.
///
/// Every call writes straight to the files without buffering, so the recording is complete up to
/// the last call even when the process is killed.
pub struct Recorder {
    dir: PathBuf,
    output: File,
    events: File,
    offset: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum RecordingError {
    #[error("{0} already holds a recording")]
    Exists(PathBuf),
    #[error("cannot write the recording in {dir}: {source}")]
    Io { dir: PathBuf, source: io::Error },
}

#[derive(Serialize)]
struct Line {
    #[serde(flatten)]
    event: Event,
    time: String,
    offset: u64,
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "lowercase")]
enum Event {
    Start { cols: u16, rows: u16 },
    Output { length: usize },
    Size { cols: u16, rows: u16 },
    End { exit_code: u8 },
}

impl Recorder {
    /// Creates `dir` (and parents) if missing and starts a recording at `size`.
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Exists`] when `dir` already holds a recording, which is never
    /// overwritten or appended to, and [`RecordingError::Io`] when the files cannot be created.
    pub fn create(dir: &Path, size: Size) -> Result<Self, RecordingError> {
        let io_error = |source| RecordingError::Io {
            dir: dir.to_owned(),
            source,
        };
        fs::create_dir_all(dir).map_err(io_error)?;

        // Checked up front so that a refusal leaves the directory untouched; `create_new` below
        // still guards against a recording appearing in between.
        for name in [OUTPUT_FILE, EVENTS_FILE] {
            if dir.join(name).try_exists().map_err(io_error)? {
                return Err(RecordingError::Exists(dir.to_owned()));
            }
        }
        let create_new = |name: &str| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(name))
                .map_err(|source| match source.kind() {
                    io::ErrorKind::AlreadyExists => RecordingError::Exists(dir.to_owned()),
                    _ => io_error(source),
                })
        };
        let output = create_new(OUTPUT_FILE)?;
        let events = create_new(EVENTS_FILE)?;

        let mut recorder = Self {
            dir: dir.to_owned(),
            output,
            events,
            offset: 0,
        };
        recorder.event(Event::Start {
            cols: size.cols,
            rows: size.rows,
        })?;
        Ok(recorder)
    }

    /// Appends a chunk of the program's output. An empty chunk records nothing.
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Io`] when a file cannot be written.
    pub fn output(&mut self, bytes: &[u8]) -> Result<(), RecordingError> {
        if bytes.is_empty() {
            return Ok(());
        }
        let line = line(
            Event::Output {
                length: bytes.len(),
            },
            self.offset,
        );
        self.output
            .write_all(bytes)
            .map_err(|source| self.io_error(source))?;
        self.offset += bytes.len() as u64;
        self.events
            .write_all(&line)
            .map_err(|source| self.io_error(source))
    }

    /// Records a change of the session size at the current position in the output.
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Io`] when the events file cannot be written.
    pub fn size_change(&mut self, size: Size) -> Result<(), RecordingError> {
        self.event(Event::Size {
            cols: size.cols,
            rows: size.rows,
        })
    }

    /// Ends the recording with the program's exit code.
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Io`] when the events file cannot be written.
    pub fn end(mut self, exit_code: u8) -> Result<(), RecordingError> {
        self.event(Event::End { exit_code })
    }

    fn event(&mut self, event: Event) -> Result<(), RecordingError> {
        let line = line(event, self.offset);
        self.events
            .write_all(&line)
            .map_err(|source| self.io_error(source))
    }

    fn io_error(&self, source: io::Error) -> RecordingError {
        RecordingError::Io {
            dir: self.dir.clone(),
            source,
        }
    }
}

/// One complete line, so that each event reaches the file in a single write.
fn line(event: Event, offset: u64) -> Vec<u8> {
    let line = Line {
        event,
        time: board_core::time::format_millis(Timestamp::now()),
        offset,
    };
    let mut bytes = serde_json::to_vec(&line)
        .unwrap_or_else(|error| unreachable!("an event is always serialisable: {error}"));
    bytes.push(b'\n');
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn size(cols: u16, rows: u16) -> Size {
        Size { cols, rows }
    }

    fn events_in(dir: &Path) -> Vec<Value> {
        fs::read_to_string(dir.join(EVENTS_FILE))
            .expect("the events file is readable")
            .lines()
            .map(|line| serde_json::from_str(line).expect("every line is JSON"))
            .collect()
    }

    fn without_time(event: &Value) -> Value {
        let mut event = event.clone();
        event
            .as_object_mut()
            .expect("an event is an object")
            .remove("time");
        event
    }

    #[test]
    fn a_recording_keeps_the_output_and_every_event_in_order() {
        let dir = tempfile::tempdir().expect("a temporary directory");

        let mut recorder = Recorder::create(dir.path(), size(120, 40)).expect("create");
        recorder.output(b"hello ").expect("first chunk");
        recorder.output(b"world\r\n").expect("second chunk");
        recorder.size_change(size(119, 40)).expect("size change");
        recorder.end(3).expect("end");

        let output = fs::read(dir.path().join(OUTPUT_FILE)).expect("output");
        assert_eq!(output, b"hello world\r\n");
        let events = events_in(dir.path());
        let expected = [
            json!({"event": "start", "offset": 0, "cols": 120, "rows": 40}),
            json!({"event": "output", "offset": 0, "length": 6}),
            json!({"event": "output", "offset": 6, "length": 7}),
            json!({"event": "size", "offset": 13, "cols": 119, "rows": 40}),
            json!({"event": "end", "offset": 13, "exit_code": 3}),
        ];
        assert_eq!(
            events.iter().map(without_time).collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn every_time_parses_and_the_times_do_not_decrease() {
        let dir = tempfile::tempdir().expect("a temporary directory");

        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(b"a").expect("chunk");
        recorder.size_change(size(81, 24)).expect("size change");
        recorder.end(0).expect("end");

        let times: Vec<Timestamp> = events_in(dir.path())
            .iter()
            .map(|event| {
                let text = event["time"].as_str().expect("a time text");
                board_core::time::parse(text).expect("a board timestamp")
            })
            .collect();
        assert_eq!(times.len(), 4);
        assert!(times.is_sorted());
    }

    #[test]
    fn create_makes_a_missing_nested_directory() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let nested = dir.path().join("a").join("b").join("recording");

        Recorder::create(&nested, size(80, 24)).expect("create");

        assert!(nested.join(OUTPUT_FILE).is_file());
        assert!(nested.join(EVENTS_FILE).is_file());
    }

    #[test]
    fn create_refuses_a_directory_holding_an_output_file_and_changes_nothing() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        fs::write(dir.path().join(OUTPUT_FILE), b"earlier").expect("seed");

        let result = Recorder::create(dir.path(), size(80, 24));

        assert!(matches!(result, Err(RecordingError::Exists(path)) if path == dir.path()));
        assert_eq!(
            fs::read(dir.path().join(OUTPUT_FILE)).expect("output"),
            b"earlier"
        );
        assert!(!dir.path().join(EVENTS_FILE).exists());
    }

    #[test]
    fn create_refuses_a_directory_holding_an_events_file_and_changes_nothing() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        fs::write(dir.path().join(EVENTS_FILE), b"earlier").expect("seed");

        let result = Recorder::create(dir.path(), size(80, 24));

        assert!(matches!(result, Err(RecordingError::Exists(path)) if path == dir.path()));
        assert_eq!(
            fs::read(dir.path().join(EVENTS_FILE)).expect("events"),
            b"earlier"
        );
        assert!(!dir.path().join(OUTPUT_FILE).exists());
    }

    #[test]
    fn output_with_every_byte_value_is_stored_exactly() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let bytes: Vec<u8> = (0..=u8::MAX).collect();

        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(&bytes).expect("chunk");
        recorder.end(0).expect("end");

        assert_eq!(
            fs::read(dir.path().join(OUTPUT_FILE)).expect("output"),
            bytes
        );
        let events = events_in(dir.path());
        assert_eq!(events[1]["length"], 256);
    }

    #[test]
    fn an_empty_chunk_writes_nothing() {
        let dir = tempfile::tempdir().expect("a temporary directory");

        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(b"").expect("empty chunk");

        assert_eq!(fs::read(dir.path().join(OUTPUT_FILE)).expect("output"), b"");
        assert_eq!(events_in(dir.path()).len(), 1);
    }

    #[test]
    fn a_recording_is_readable_before_it_ends() {
        let dir = tempfile::tempdir().expect("a temporary directory");

        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(b"partial").expect("chunk");

        assert_eq!(
            fs::read(dir.path().join(OUTPUT_FILE)).expect("output"),
            b"partial"
        );
        assert_eq!(events_in(dir.path()).len(), 2);
    }
}
