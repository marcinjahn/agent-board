//! The error a named launcher leaves for whoever asked for the session, in
//! `<name>.error` next to the control sockets.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use vte::{Parser, Perform};

use crate::socket_dir::{ERROR_EXTENSION, SessionName, SocketDirectory};

const FILE_MODE: u32 = 0o600;
/// How much of the program's raw output a session host keeps for the report.
const TAIL_CAPACITY: usize = 64 * 1024;
/// How much of the program's output as plain text a report holds.
const OUTPUT_LIMIT: usize = 8192;

/// What a launcher reports: why it failed, or how its program ended before a board server
/// joined the session. Readers ignore fields they do not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorReport {
    pub name: SessionName,
    /// UTC, as the board formats the times of its events.
    pub time: String,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Outcome {
    /// The launcher failed; `reason` is what it printed, without the program name.
    Failed { reason: String },
    /// The program ended; `output` is the end of what it printed, as plain text.
    Ended { exit_code: u8, output: String },
}

impl ErrorReport {
    #[must_use]
    pub fn failed(name: &SessionName, reason: impl Into<String>) -> Self {
        Self::new(
            name,
            Outcome::Failed {
                reason: reason.into(),
            },
        )
    }

    /// `raw_output_tail` is the end of the program's raw output, as kept by [`OutputTail`].
    #[must_use]
    pub fn ended(name: &SessionName, exit_code: u8, raw_output_tail: &[u8]) -> Self {
        Self::new(
            name,
            Outcome::Ended {
                exit_code,
                output: plain_text_tail(raw_output_tail),
            },
        )
    }

    fn new(name: &SessionName, outcome: Outcome) -> Self {
        Self {
            name: name.clone(),
            time: board_core::time::format_millis(Timestamp::now()),
            outcome,
        }
    }
}

/// The last 64 KiB of a program's raw output.
#[derive(Debug, Default)]
pub struct OutputTail {
    // Trimmed to the capacity only when it has grown to twice that, to move bytes rarely.
    bytes: Vec<u8>,
}

impl OutputTail {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, output: &[u8]) {
        self.bytes.extend_from_slice(output);
        if self.bytes.len() >= 2 * TAIL_CAPACITY {
            self.bytes.drain(..self.bytes.len() - TAIL_CAPACITY);
        }
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[self.bytes.len().saturating_sub(TAIL_CAPACITY)..]
    }
}

/// Writes `report` to `<name>.error`, replacing an earlier one, so that no reader sees it half
/// written.
///
/// # Errors
///
/// Returns the I/O error when the report cannot be written.
pub fn write(directory: &SocketDirectory, report: &ErrorReport) -> io::Result<()> {
    let mut content = serde_json::to_vec(report).map_err(io::Error::other)?;
    content.push(b'\n');
    let temporary = directory
        .path()
        .join(temporary_file_name(&report.name, std::process::id()));
    let written = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(FILE_MODE)
        .open(&temporary)
        .and_then(|mut file| file.write_all(&content))
        .and_then(|()| fs::rename(&temporary, directory.error_path(&report.name)));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// `.<name>.error.<pid>`, what a report is written to before it takes its name. A name that starts
/// with '.' is never a valid session name, so the file is never taken for a session.
fn temporary_file_name(name: &SessionName, pid: u32) -> String {
    format!(".{name}.{ERROR_EXTENSION}.{pid}")
}

/// The session whose unfinished report `file_name` is, if it is one.
pub(crate) fn temporary_file_owner(file_name: &str) -> Option<SessionName> {
    let (rest, pid) = file_name.strip_prefix('.')?.rsplit_once('.')?;
    let (name, extension) = rest.rsplit_once('.')?;
    let is_pid = !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit());
    (is_pid && extension == ERROR_EXTENSION)
        .then(|| name.parse().ok())
        .flatten()
}

/// Removes the error file of `name`; one that is absent is fine.
///
/// # Errors
///
/// Returns the I/O error when an existing file cannot be removed.
pub fn remove(directory: &SocketDirectory, name: &SessionName) -> io::Result<()> {
    match fs::remove_file(directory.error_path(name)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Reads the error file of `name`, if there is one.
///
/// # Errors
///
/// Returns the I/O error when the file cannot be read, and [`io::ErrorKind::InvalidData`] when
/// it is not a report.
pub fn read(directory: &SocketDirectory, name: &SessionName) -> io::Result<Option<ErrorReport>> {
    let content = match fs::read(directory.error_path(name)) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    serde_json::from_slice(&content)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Reads the error file of `name` and deletes it, even when it cannot be understood. Where there is
/// none to read, nothing is deleted: a report written since then stays for the next call.
///
/// # Errors
///
/// As [`read`], and when the file cannot be removed.
pub fn take(directory: &SocketDirectory, name: &SessionName) -> io::Result<Option<ErrorReport>> {
    take_with(directory, name, || {})
}

/// `after_read` runs between reading and deleting.
fn take_with(
    directory: &SocketDirectory,
    name: &SessionName,
    after_read: impl FnOnce(),
) -> io::Result<Option<ErrorReport>> {
    let report = read(directory, name);
    after_read();
    if matches!(report, Ok(None)) {
        return report;
    }
    remove(directory, name)?;
    report
}

/// Strips escape and control sequences from `raw` and keeps its last [`OUTPUT_LIMIT`] bytes.
fn plain_text_tail(raw: &[u8]) -> String {
    let mut plain = PlainText::default();
    Parser::new().advance(&mut plain, raw);
    let text = plain.text;
    let mut start = text.len().saturating_sub(OUTPUT_LIMIT);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_owned()
}

/// Keeps the printed characters, newlines and tabs. A carriage return, alone or before a line
/// feed, is one newline.
#[derive(Default)]
struct PlainText {
    text: String,
    after_carriage_return: bool,
}

impl Perform for PlainText {
    fn print(&mut self, character: char) {
        // The parser prints DEL and the C1 controls its UTF-8 decoding yields as characters.
        if !character.is_control() {
            self.text.push(character);
            self.after_carriage_return = false;
        }
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\r' => {
                self.text.push('\n');
                self.after_carriage_return = true;
            }
            b'\n' => {
                if !self.after_carriage_return {
                    self.text.push('\n');
                }
                self.after_carriage_return = false;
            }
            b'\t' => {
                self.text.push('\t');
                self.after_carriage_return = false;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use serde_json::{Value, json};

    use super::*;
    use crate::socket_dir::RUNTIME_DIR_VARIABLE;

    fn directory_in(runtime: &Path) -> SocketDirectory {
        let directory = SocketDirectory::from_lookup(
            |variable| (variable == RUNTIME_DIR_VARIABLE).then(|| OsString::from(runtime)),
            None,
        )
        .unwrap();
        directory.ensure().unwrap();
        directory
    }

    fn name() -> SessionName {
        "api".parse().unwrap()
    }

    fn output_of(raw: &[u8]) -> String {
        match ErrorReport::ended(&name(), 0, raw).outcome {
            Outcome::Ended { output, .. } => output,
            Outcome::Failed { .. } => unreachable!("an ended report"),
        }
    }

    fn json_of(report: &ErrorReport) -> Value {
        serde_json::to_value(report).unwrap()
    }

    #[test]
    fn a_failure_is_written_with_its_reason_only() {
        let report = ErrorReport::failed(&name(), "cannot start the session: no such file");

        let json = json_of(&report);

        assert_eq!(
            json,
            json!({
                "name": "api",
                "time": report.time,
                "reason": "cannot start the session: no such file",
            })
        );
    }

    #[test]
    fn an_ended_program_is_written_with_its_exit_code_and_output_only() {
        let report = ErrorReport::ended(&name(), 3, b"boom\r\n");

        let json = json_of(&report);

        assert_eq!(
            json,
            json!({"name": "api", "time": report.time, "exit_code": 3, "output": "boom\n"})
        );
    }

    #[test]
    fn the_time_is_a_board_event_time() {
        let report = ErrorReport::failed(&name(), "x");

        assert!(board_core::time::parse(&report.time).is_ok());
        assert!(report.time.ends_with('Z'));
        assert_eq!(report.time.len(), "2026-01-02T03:04:05.678Z".len());
    }

    #[test]
    fn a_written_report_is_private_and_read_back() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let report = ErrorReport::ended(&name(), 3, b"boom");

        write(&directory, &report).unwrap();

        let path = directory.error_path(&name());
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.ends_with("}\n"));
        assert_eq!(content.matches('\n').count(), 1);
        assert_eq!(read(&directory, &name()).unwrap(), Some(report));
    }

    #[test]
    fn writing_replaces_an_earlier_report_and_leaves_no_temporary_file() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        write(&directory, &ErrorReport::failed(&name(), "first")).unwrap();
        let second = ErrorReport::failed(&name(), "second");

        write(&directory, &second).unwrap();

        assert_eq!(read(&directory, &name()).unwrap(), Some(second));
        let files: Vec<_> = fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(files, [OsString::from("api.error")]);
    }

    #[test]
    fn the_temporary_file_is_never_taken_for_a_session_or_the_report() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        // Stands for a report half written under the name `write` gives its temporary file.
        let temporary = directory
            .path()
            .join(format!(".api.error.{}", std::process::id()));
        fs::write(&temporary, b"{\"name\":\"ap").unwrap();

        assert!(read(&directory, &name()).unwrap().is_none());
        assert_eq!(directory.sessions().unwrap(), Vec::new());
        assert!(".api.error".parse::<SessionName>().is_err());
    }

    #[test]
    fn a_failed_write_removes_its_temporary_file() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        // A directory under the final name makes the rename fail.
        fs::create_dir(directory.error_path(&name())).unwrap();

        let result = write(&directory, &ErrorReport::failed(&name(), "x"));

        assert!(result.is_err());
        let files = fs::read_dir(directory.path()).unwrap().count();
        assert_eq!(files, 1);
    }

    #[test]
    fn nothing_is_read_where_nothing_was_written() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());

        assert!(read(&directory, &name()).unwrap().is_none());
        assert!(take(&directory, &name()).unwrap().is_none());
        remove(&directory, &name()).unwrap();
    }

    #[test]
    fn take_reads_the_report_and_deletes_it() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let report = ErrorReport::failed(&name(), "x");
        write(&directory, &report).unwrap();

        let taken = take(&directory, &name()).unwrap();

        assert_eq!(taken, Some(report));
        assert!(!directory.error_path(&name()).exists());
    }

    #[test]
    fn take_deletes_a_file_that_is_not_a_report() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        fs::write(directory.error_path(&name()), b"not json").unwrap();

        let taken = take(&directory, &name());

        assert_eq!(taken.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(!directory.error_path(&name()).exists());
    }

    #[test]
    fn a_report_written_after_nothing_was_read_is_left_for_the_next_take() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let report = ErrorReport::failed(&name(), "x");

        let taken = take_with(&directory, &name(), || write(&directory, &report).unwrap());

        assert_eq!(taken.unwrap(), None);
        assert!(directory.error_path(&name()).exists());
        assert_eq!(take(&directory, &name()).unwrap(), Some(report));
    }

    #[test]
    fn unknown_fields_are_ignored_on_reading() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let content = json!({
            "name": "api",
            "time": "2026-01-02T03:04:05.678Z",
            "exit_code": 3,
            "output": "boom",
            "signal": "TERM",
            "extra": {"a": 1},
        });
        fs::write(directory.error_path(&name()), content.to_string()).unwrap();

        let report = read(&directory, &name()).unwrap().unwrap();

        assert_eq!(report.time, "2026-01-02T03:04:05.678Z");
        assert_eq!(
            report.outcome,
            Outcome::Ended {
                exit_code: 3,
                output: "boom".to_owned()
            }
        );
    }

    #[test]
    fn a_failure_with_unknown_fields_is_read_as_a_failure() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let content = json!({"name": "api", "time": "t", "reason": "x", "extra": 1});
        fs::write(directory.error_path(&name()), content.to_string()).unwrap();

        let report = read(&directory, &name()).unwrap().unwrap();

        assert_eq!(
            report.outcome,
            Outcome::Failed {
                reason: "x".to_owned()
            }
        );
    }

    #[test]
    fn printed_text_newlines_and_tabs_are_kept() {
        assert_eq!(output_of(b"one\n\ttwo \xc5\xbc\n"), "one\n\ttwo \u{17c}\n");
    }

    #[test]
    fn escape_and_control_sequences_are_removed() {
        let raw = b"\x1b[1;31mred\x1b[0m \x1b]0;a title\x07ok \x1b]8;;http://x\x1b\\link\
                    \x1bP1$r0m\x1b\\ \x1b_Gi=1;data\x1b\\ \x1b^private\x1b\\ \x1bXstring\x1b\\ \
                    \x1b7\x1b8\x1b=\x1b(B\x07\x08\x00\x0b\x0c\x0e\x7f!";

        assert_eq!(output_of(raw), "red ok link    !");
    }

    #[test]
    fn c1_controls_written_as_characters_are_removed() {
        assert_eq!(output_of("a\u{85}b\u{9b}c\u{7f}".as_bytes()), "abc");
    }

    #[test]
    fn carriage_returns_become_newlines() {
        assert_eq!(output_of(b"a\r\nb\rc\r\r\nd\n\ne"), "a\nb\nc\n\nd\n\ne");
    }

    #[test]
    fn invalid_utf8_is_replaced() {
        let output = output_of(b"a\xffb\xc3(c\xe2\x82");

        assert!(output.starts_with("a\u{fffd}b"));
        assert!(output.contains('c'));
        assert!(output.contains('\u{fffd}'));
        assert!(!output.contains('\0'));
    }

    #[test]
    fn long_output_is_cut_to_its_last_8192_bytes() {
        let raw: Vec<u8> = (b'a'..=b'z').cycle().take(20_000).collect();

        let output = output_of(&raw);

        assert_eq!(output.len(), 8192);
        assert_eq!(output.as_bytes(), &raw[raw.len() - 8192..]);
    }

    #[test]
    fn the_cut_does_not_split_a_character() {
        // Each character takes 3 bytes, and 8192 is not a multiple of 3.
        let raw = "\u{20ac}".repeat(5000).into_bytes();

        let output = output_of(&raw);

        assert_eq!(output.len(), 8190);
        assert!(output.chars().all(|character| character == '\u{20ac}'));
    }

    #[test]
    fn output_that_fits_is_kept_whole() {
        assert_eq!(output_of(b""), "");
        assert_eq!(output_of(&[b'x'; 8192]).len(), 8192);
    }

    #[test]
    fn the_tail_keeps_the_last_64_kib() {
        let mut tail = OutputTail::new();
        let total = 300_000_usize;
        let all: Vec<u8> = (0..=250).cycle().take(total).collect();

        for chunk in all.chunks(7_000) {
            tail.push(chunk);
        }

        assert_eq!(tail.as_bytes(), &all[total - 64 * 1024..]);
    }

    #[test]
    fn the_tail_never_holds_more_than_64_kib_nor_less_than_it_was_given() {
        let mut tail = OutputTail::new();

        tail.push(b"short");
        assert_eq!(tail.as_bytes(), b"short");

        let mut pushed = 5;
        for _ in 0..40 {
            tail.push(&[b'x'; 5000]);
            pushed += 5000;
            assert_eq!(tail.as_bytes().len(), pushed.min(64 * 1024));
        }
    }

    #[test]
    fn one_push_larger_than_the_tail_keeps_its_end() {
        let mut tail = OutputTail::new();
        let big: Vec<u8> = (0..=252).cycle().take(500_000).collect();

        tail.push(&big);

        assert_eq!(tail.as_bytes(), &big[big.len() - 64 * 1024..]);
    }
}
