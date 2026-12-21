//! Recording a session's output with its sizes and timestamps, and reading a recording back.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::Size;
use crate::host::OwnerReason;
use crate::protocol::ViewerKind;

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
    #[error("cannot read the recording in {dir}: {source}")]
    Read { dir: PathBuf, source: io::Error },
    #[error("the recording in {dir} is invalid at event {line}: {problem}")]
    Invalid {
        dir: PathBuf,
        /// The 1-based line of the event in the events file; one past the last for a problem
        /// found at the end.
        line: usize,
        problem: InvalidRecording,
    },
}

/// What makes a recording unreadable.
#[derive(Debug, thiserror::Error)]
pub enum InvalidRecording {
    #[error("not an event: {0}")]
    NotAnEvent(serde_json::Error),
    #[error("the recording does not begin with a start event")]
    NoStart,
    #[error("a second start event")]
    SecondStart,
    #[error("an event after the end event")]
    AfterEnd,
    #[error("the offset is {found}, but the output before it is {expected} bytes")]
    Offset { expected: u64, found: u64 },
    #[error("the output events cover {covered} bytes, but the output file holds {length}")]
    OutputLength { covered: u64, length: u64 },
    #[error("an owner event names a viewer without its kind, or a kind without a viewer")]
    OwnerViewer,
}

#[derive(Serialize, Deserialize)]
struct Line {
    #[serde(flatten)]
    event: Event,
    time: String,
    offset: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
enum Event {
    Start {
        cols: u16,
        rows: u16,
    },
    Output {
        length: usize,
    },
    Size {
        cols: u16,
        rows: u16,
    },
    Owner {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        viewer: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<ViewerKind>,
        reason: OwnerReason,
    },
    End {
        exit_code: u8,
    },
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

    /// Records a change of the size owner at the current position in the output: the viewer that
    /// owns the size from now on, with its kind, or nobody, and why.
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Io`] when the events file cannot be written.
    pub fn owner_change(
        &mut self,
        owner: Option<(u64, ViewerKind)>,
        reason: OwnerReason,
    ) -> Result<(), RecordingError> {
        let (viewer, kind) = owner.unzip();
        self.event(Event::Owner {
            viewer,
            kind,
            reason,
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

/// A recording read back from its directory, its events in the order they were recorded.
#[derive(Debug)]
pub struct Recording {
    events: Vec<RecordedEvent>,
}

/// One recorded event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedEvent {
    /// When the event was recorded, as written in the recording.
    pub time: String,
    /// The position in the program's output at which the event happened.
    pub offset: u64,
    pub kind: RecordedKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedKind {
    /// The recording began with the session at this size.
    Start(Size),
    /// A chunk of the program's output.
    Output(Vec<u8>),
    /// The session changed to this size.
    Size(Size),
    /// The size owner changed: the viewer that owns the size from then on, with its kind, or
    /// nobody, and why.
    Owner {
        viewer: Option<(u64, ViewerKind)>,
        reason: OwnerReason,
    },
    /// The program exited with this code.
    End(u8),
}

impl Recording {
    /// Reads the recording in `dir`, which may be still in progress and so without an end.
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Read`] when a file cannot be read, and
    /// [`RecordingError::Invalid`] when the events are malformed, out of order, or do not account
    /// for the output file exactly.
    pub fn open(dir: &Path) -> Result<Self, RecordingError> {
        let read_error = |source| RecordingError::Read {
            dir: dir.to_owned(),
            source,
        };
        let output = fs::read(dir.join(OUTPUT_FILE)).map_err(read_error)?;
        let events = fs::read_to_string(dir.join(EVENTS_FILE)).map_err(read_error)?;
        let lines: Vec<&str> = events.lines().collect();
        let invalid = |line, problem| RecordingError::Invalid {
            dir: dir.to_owned(),
            line,
            problem,
        };

        let mut recorded = Vec::with_capacity(lines.len());
        let mut position: u64 = 0;
        let mut ended = false;
        for (index, text) in lines.iter().enumerate() {
            let number = index + 1;
            let line: Line = serde_json::from_str(text)
                .map_err(|error| invalid(number, InvalidRecording::NotAnEvent(error)))?;
            if ended {
                return Err(invalid(number, InvalidRecording::AfterEnd));
            }
            if line.offset != position {
                return Err(invalid(
                    number,
                    InvalidRecording::Offset {
                        expected: position,
                        found: line.offset,
                    },
                ));
            }
            let kind = match (index, line.event) {
                (0, Event::Start { cols, rows }) => RecordedKind::Start(Size { cols, rows }),
                (0, _) => return Err(invalid(number, InvalidRecording::NoStart)),
                (_, Event::Start { .. }) => {
                    return Err(invalid(number, InvalidRecording::SecondStart));
                }
                (_, Event::Output { length }) => {
                    let chunk = usize::try_from(position)
                        .ok()
                        .and_then(|start| output.get(start..start.checked_add(length)?))
                        .ok_or_else(|| {
                            invalid(
                                number,
                                InvalidRecording::OutputLength {
                                    covered: position.saturating_add(length as u64),
                                    length: output.len() as u64,
                                },
                            )
                        })?;
                    position += length as u64;
                    RecordedKind::Output(chunk.to_vec())
                }
                (_, Event::Size { cols, rows }) => RecordedKind::Size(Size { cols, rows }),
                (
                    _,
                    Event::Owner {
                        viewer,
                        kind,
                        reason,
                    },
                ) => {
                    let viewer = match (viewer, kind) {
                        (Some(viewer), Some(kind)) => Some((viewer, kind)),
                        (None, None) => None,
                        _ => return Err(invalid(number, InvalidRecording::OwnerViewer)),
                    };
                    RecordedKind::Owner { viewer, reason }
                }
                (_, Event::End { exit_code }) => {
                    ended = true;
                    RecordedKind::End(exit_code)
                }
            };
            recorded.push(RecordedEvent {
                time: line.time,
                offset: line.offset,
                kind,
            });
        }
        if recorded.is_empty() {
            return Err(invalid(1, InvalidRecording::NoStart));
        }
        if position != output.len() as u64 {
            return Err(invalid(
                lines.len() + 1,
                InvalidRecording::OutputLength {
                    covered: position,
                    length: output.len() as u64,
                },
            ));
        }
        Ok(Self { events: recorded })
    }

    #[must_use]
    pub fn events(&self) -> &[RecordedEvent] {
        &self.events
    }

    #[must_use]
    pub fn into_events(self) -> Vec<RecordedEvent> {
        self.events
    }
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

    fn recorded(dir: &Path) -> Vec<(u64, RecordedKind)> {
        Recording::open(dir)
            .expect("a readable recording")
            .into_events()
            .into_iter()
            .map(|event| (event.offset, event.kind))
            .collect()
    }

    fn invalid_problem(dir: &Path) -> (usize, InvalidRecording) {
        match Recording::open(dir) {
            Err(RecordingError::Invalid { line, problem, .. }) => (line, problem),
            other => panic!("expected an invalid recording, got {other:?}"),
        }
    }

    fn write_recording(dir: &Path, output: &[u8], events: &[Value]) {
        fs::write(dir.join(OUTPUT_FILE), output).expect("output");
        let lines: String = events
            .iter()
            .map(|event| event.to_string() + "\n")
            .collect();
        fs::write(dir.join(EVENTS_FILE), lines).expect("events");
    }

    #[test]
    fn a_recording_reads_back_what_the_recorder_wrote() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut recorder = Recorder::create(dir.path(), size(120, 40)).expect("create");
        recorder.output(b"alpha ").expect("first chunk");
        recorder.size_change(size(100, 30)).expect("size change");
        recorder.output(b"beta\r\n").expect("second chunk");
        recorder.end(3).expect("end");

        let events = recorded(dir.path());

        assert_eq!(
            events,
            [
                (0, RecordedKind::Start(size(120, 40))),
                (0, RecordedKind::Output(b"alpha ".to_vec())),
                (6, RecordedKind::Size(size(100, 30))),
                (6, RecordedKind::Output(b"beta\r\n".to_vec())),
                (12, RecordedKind::End(3)),
            ]
        );
    }

    #[test]
    fn owner_changes_are_written_with_the_viewer_or_without_one_and_before_the_size() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(b"ab").expect("chunk");
        recorder
            .owner_change(Some((3, ViewerKind::Browser)), OwnerReason::PageAsked)
            .expect("owner change");
        recorder.size_change(size(60, 20)).expect("size change");
        recorder
            .owner_change(None, OwnerReason::OwnerLeft)
            .expect("owner change");
        recorder
            .owner_change(Some((0, ViewerKind::Desktop)), OwnerReason::HandedOver)
            .expect("owner change");
        recorder.end(0).expect("end");

        let written: Vec<Value> = events_in(dir.path()).iter().map(without_time).collect();

        assert_eq!(
            written[2..5],
            [
                json!({"event": "owner", "offset": 2, "viewer": 3, "kind": "browser", "reason": "page_asked"}),
                json!({"event": "size", "offset": 2, "cols": 60, "rows": 20}),
                json!({"event": "owner", "offset": 2, "reason": "owner_left"}),
            ]
        );
        assert_eq!(
            written[5],
            json!({"event": "owner", "offset": 2, "viewer": 0, "kind": "desktop", "reason": "handed_over"})
        );
        assert_eq!(
            recorded(dir.path()),
            [
                (0, RecordedKind::Start(size(80, 24))),
                (0, RecordedKind::Output(b"ab".to_vec())),
                (
                    2,
                    RecordedKind::Owner {
                        viewer: Some((3, ViewerKind::Browser)),
                        reason: OwnerReason::PageAsked
                    }
                ),
                (2, RecordedKind::Size(size(60, 20))),
                (
                    2,
                    RecordedKind::Owner {
                        viewer: None,
                        reason: OwnerReason::OwnerLeft
                    }
                ),
                (
                    2,
                    RecordedKind::Owner {
                        viewer: Some((0, ViewerKind::Desktop)),
                        reason: OwnerReason::HandedOver
                    }
                ),
                (2, RecordedKind::End(0)),
            ]
        );
    }

    #[test]
    fn every_owner_reason_reads_back_by_its_name() {
        let reasons = [
            ("typed", OwnerReason::Typed),
            ("focus_report", OwnerReason::FocusReport),
            ("page_asked", OwnerReason::PageAsked),
            ("browser_input", OwnerReason::BrowserInput),
            ("desktop_joined", OwnerReason::DesktopJoined),
            ("gave_up", OwnerReason::GaveUp),
            ("owner_left", OwnerReason::OwnerLeft),
            ("handed_over", OwnerReason::HandedOver),
        ];
        let dir = tempfile::tempdir().expect("a temporary directory");
        let events: Vec<Value> =
            std::iter::once(
                json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24}),
            )
            .chain(reasons.iter().map(
                |(name, _)| json!({"event": "owner", "time": "t", "offset": 0, "reason": name}),
            ))
            .collect();
        write_recording(dir.path(), b"", &events);

        let read: Vec<RecordedKind> = recorded(dir.path())
            .into_iter()
            .skip(1)
            .map(|(_, kind)| kind)
            .collect();

        let expected: Vec<RecordedKind> = reasons
            .iter()
            .map(|&(_, reason)| RecordedKind::Owner {
                viewer: None,
                reason,
            })
            .collect();
        assert_eq!(read, expected);
    }

    #[test]
    fn a_recording_without_owner_events_reads_as_before() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        write_recording(
            dir.path(),
            b"abc",
            &[
                json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24}),
                json!({"event": "output", "time": "t", "offset": 0, "length": 3}),
                json!({"event": "size", "time": "t", "offset": 3, "cols": 81, "rows": 24}),
                json!({"event": "end", "time": "t", "offset": 3, "exit_code": 0}),
            ],
        );

        assert_eq!(
            recorded(dir.path()),
            [
                (0, RecordedKind::Start(size(80, 24))),
                (0, RecordedKind::Output(b"abc".to_vec())),
                (3, RecordedKind::Size(size(81, 24))),
                (3, RecordedKind::End(0)),
            ]
        );
    }

    #[test]
    fn an_owner_event_with_a_viewer_or_a_kind_alone_or_an_unknown_reason_is_rejected() {
        let owners = [
            json!({"event": "owner", "time": "t", "offset": 0, "viewer": 3, "reason": "typed"}),
            json!({"event": "owner", "time": "t", "offset": 0, "kind": "desktop", "reason": "typed"}),
            json!({"event": "owner", "time": "t", "offset": 0, "reason": "guessed"}),
            json!({"event": "owner", "time": "t", "offset": 0}),
        ];
        for (index, owner) in owners.into_iter().enumerate() {
            let dir = tempfile::tempdir().expect("a temporary directory");
            write_recording(
                dir.path(),
                b"",
                &[
                    json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24}),
                    owner,
                ],
            );

            let (line, problem) = invalid_problem(dir.path());

            assert_eq!(line, 2, "{index}");
            assert!(
                matches!(
                    (index, problem),
                    (0 | 1, InvalidRecording::OwnerViewer)
                        | (2 | 3, InvalidRecording::NotAnEvent(_))
                ),
                "{index}"
            );
        }
    }

    #[test]
    fn a_recording_keeps_the_time_of_every_event() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(b"a").expect("chunk");

        let recording = Recording::open(dir.path()).expect("a readable recording");

        let written: Vec<String> = events_in(dir.path())
            .iter()
            .map(|event| event["time"].as_str().expect("a time text").to_owned())
            .collect();
        let read: Vec<String> = recording
            .events()
            .iter()
            .map(|event| event.time.clone())
            .collect();
        assert_eq!(read, written);
    }

    #[test]
    fn a_recording_in_progress_reads_without_an_end() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(b"partial").expect("chunk");

        let events = recorded(dir.path());

        assert_eq!(
            events,
            [
                (0, RecordedKind::Start(size(80, 24))),
                (0, RecordedKind::Output(b"partial".to_vec())),
            ]
        );
    }

    #[test]
    fn output_with_every_byte_value_reads_back_exactly() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let bytes: Vec<u8> = (0..=u8::MAX).collect();
        let mut recorder = Recorder::create(dir.path(), size(80, 24)).expect("create");
        recorder.output(&bytes).expect("chunk");

        let events = recorded(dir.path());

        assert_eq!(events[1], (0, RecordedKind::Output(bytes)));
    }

    #[test]
    fn a_missing_recording_cannot_be_read() {
        let dir = tempfile::tempdir().expect("a temporary directory");

        let result = Recording::open(dir.path());

        assert!(matches!(result, Err(RecordingError::Read { .. })));
    }

    #[test]
    fn an_output_event_beyond_the_output_file_is_rejected() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        write_recording(
            dir.path(),
            b"abc",
            &[
                json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24}),
                json!({"event": "output", "time": "t", "offset": 0, "length": 4}),
            ],
        );

        let (line, problem) = invalid_problem(dir.path());

        assert_eq!(line, 2);
        assert!(matches!(
            problem,
            InvalidRecording::OutputLength {
                covered: 4,
                length: 3
            }
        ));
    }

    #[test]
    fn output_the_events_do_not_cover_is_rejected() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        write_recording(
            dir.path(),
            b"abcdef",
            &[
                json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24}),
                json!({"event": "output", "time": "t", "offset": 0, "length": 4}),
            ],
        );

        let (line, problem) = invalid_problem(dir.path());

        assert_eq!(line, 3);
        assert!(matches!(
            problem,
            InvalidRecording::OutputLength {
                covered: 4,
                length: 6
            }
        ));
    }

    #[test]
    fn an_offset_that_does_not_follow_the_output_before_it_is_rejected() {
        for (offset, line) in [(2, 3), (5, 3)] {
            let dir = tempfile::tempdir().expect("a temporary directory");
            write_recording(
                dir.path(),
                b"abcdef",
                &[
                    json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24}),
                    json!({"event": "output", "time": "t", "offset": 0, "length": 3}),
                    json!({"event": "output", "time": "t", "offset": offset, "length": 3}),
                ],
            );

            let problem = invalid_problem(dir.path());

            assert_eq!(problem.0, line);
            assert!(
                matches!(problem.1, InvalidRecording::Offset { expected: 3, found } if found == offset)
            );
        }
    }

    #[test]
    fn a_size_event_away_from_the_output_position_is_rejected() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        write_recording(
            dir.path(),
            b"abc",
            &[
                json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24}),
                json!({"event": "output", "time": "t", "offset": 0, "length": 3}),
                json!({"event": "size", "time": "t", "offset": 1, "cols": 81, "rows": 24}),
            ],
        );

        let (line, problem) = invalid_problem(dir.path());

        assert_eq!(line, 3);
        assert!(matches!(
            problem,
            InvalidRecording::Offset {
                expected: 3,
                found: 1
            }
        ));
    }

    #[test]
    fn a_recording_must_begin_with_its_only_start_and_stop_at_its_end() {
        let start = json!({"event": "start", "time": "t", "offset": 0, "cols": 80, "rows": 24});
        let end = json!({"event": "end", "time": "t", "offset": 0, "exit_code": 0});
        let cases = [
            (vec![], 1, "empty"),
            (vec![end.clone()], 1, "no start"),
            (vec![start.clone(), start.clone()], 2, "second start"),
            (vec![start, end.clone(), end], 3, "after the end"),
        ];

        for (events, expected_line, name) in cases {
            let dir = tempfile::tempdir().expect("a temporary directory");
            write_recording(dir.path(), b"", &events);

            let (line, problem) = invalid_problem(dir.path());

            assert_eq!(line, expected_line, "{name}");
            assert!(
                matches!(
                    (name, problem),
                    ("empty" | "no start", InvalidRecording::NoStart)
                        | ("second start", InvalidRecording::SecondStart)
                        | ("after the end", InvalidRecording::AfterEnd)
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn a_line_that_is_not_an_event_is_rejected() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        fs::write(dir.path().join(OUTPUT_FILE), b"").expect("output");
        fs::write(
            dir.path().join(EVENTS_FILE),
            "{\"event\":\"start\",\"time\":\"t\",\"offset\":0,\"cols\":80,\"rows\":24}\n{\"event\":\"paused\"}\n",
        )
        .expect("events");

        let (line, problem) = invalid_problem(dir.path());

        assert_eq!(line, 2);
        assert!(matches!(problem, InvalidRecording::NotAnEvent(_)));
    }
}
