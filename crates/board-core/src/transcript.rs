//! The titles of a session from its Claude Code transcript.
//!
//! A transcript is `<sid>.jsonl` in one of the project directories of the projects directory. Its
//! form is Claude Code's own and undocumented, so anything that deviates from the known title lines
//! is no title, silently. Only cleaned titles ever leave this module, never any other part of a
//! line. Reads are bounded: the first takes a fixed piece of the file's end, later ones only what
//! was appended, so a transcript of any size costs at most a fixed amount per read.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use rustix::fs::{Mode, OFlags};
use serde_json::Value;

/// The most bytes of a transcript's end read when it is read for the first time.
pub const FIRST_READ_BYTES: u64 = 2 * 1024 * 1024;
/// The most bytes read of what was appended to a transcript since the last read; when more was
/// appended, only this much of the end is read.
pub const APPENDED_READ_BYTES: u64 = 2 * 1024 * 1024;
/// The longest line looked at; longer lines are skipped unparsed.
pub const LINE_LIMIT: usize = 64 * 1024;
/// The most chars a title keeps; a longer one is cut.
pub const TITLE_CHARS: usize = 200;

const CUSTOM_TITLE: &str = "custom-title";
const AUTOMATIC_TITLE: &str = "ai-title";

/// The project directories directly below the projects directory, sorted by name. A
/// projects directory that does not exist has none.
///
/// # Errors
///
/// When the projects directory exists but cannot be listed.
pub fn project_dirs(projects_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(projects_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    Ok(dirs)
}

/// The transcript `<sid>.jsonl` in the first of the project directories that holds one.
#[must_use]
pub fn find(project_dirs: &[PathBuf], sid: &str) -> Option<PathBuf> {
    project_dirs
        .iter()
        .map(|dir| dir.join(format!("{sid}.jsonl")))
        .find(|path| fs::symlink_metadata(path).is_ok())
}

/// The last custom title and the last automatic title of a session's transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscriptTitles {
    pub custom: Option<String>,
    pub automatic: Option<String>,
}

/// Opens a transcript for reading.
pub trait Opener: Send + Sync {
    /// Opens the file at `path` for reading.
    ///
    /// # Errors
    ///
    /// When the file cannot be opened.
    fn open(&self, path: &Path) -> io::Result<File>;
}

/// Opens transcripts on the filesystem without ever blocking on the open and without
/// following a symlink as the file itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct Filesystem;

impl Opener for Filesystem {
    fn open(&self, path: &Path) -> io::Result<File> {
        // `NONBLOCK` keeps opening a FIFO or a device from waiting; it changes nothing for
        // reading a regular file, the only kind ever read. `NOCTTY` keeps a terminal from
        // becoming the controlling terminal.
        let fd = rustix::fs::open(
            path,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NOCTTY,
            Mode::empty(),
        )
        .map_err(io::Error::from)?;
        Ok(File::from(fd))
    }
}

/// The size and modification time of a transcript when it was last read.
type Seen = (u64, Option<SystemTime>);

/// Follows one transcript, reading only what is new on each refresh.
pub struct Transcript {
    path: PathBuf,
    opener: Arc<dyn Opener>,
    last_seen: Option<Seen>,
    /// Where the next read of appended bytes starts: just after the last complete line.
    offset: u64,
    /// Whether the bytes at `offset` continue a line too long to look at.
    skipping: bool,
    titles: TranscriptTitles,
}

impl Transcript {
    /// Follows the transcript at `path` on the filesystem.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self::with_opener(path, Arc::new(Filesystem))
    }

    /// Follows the transcript at `path`, opening it with `opener`.
    #[must_use]
    pub fn with_opener(path: PathBuf, opener: Arc<dyn Opener>) -> Self {
        Self {
            path,
            opener,
            last_seen: None,
            offset: 0,
            skipping: false,
            titles: TranscriptTitles::default(),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn titles(&self) -> &TranscriptTitles {
        &self.titles
    }

    /// Reads what is new in the transcript for the session `sid` and returns how many
    /// bytes it read; 0 when the file did not change.
    ///
    /// # Errors
    ///
    /// `NotFound` when the transcript is gone; `InvalidData` when it is not a regular file; any
    /// other error of opening or reading it.
    pub fn refresh(&mut self, sid: &str) -> io::Result<u64> {
        let metadata = fs::symlink_metadata(&self.path)?;
        if self.last_seen == Some(seen(&metadata)) {
            return Ok(0);
        }

        let mut file = self.opener.open(&self.path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "not a regular file",
            ));
        }
        let len = metadata.len();

        let start = match self.last_seen {
            Some(_) if len >= self.offset && len - self.offset <= APPENDED_READ_BYTES => {
                self.offset
            }
            Some(_) if len >= self.offset => {
                let start = len - APPENDED_READ_BYTES;
                self.skipping = start > 0;
                start
            }
            _ => {
                self.titles = TranscriptTitles::default();
                let start = len.saturating_sub(FIRST_READ_BYTES);
                self.skipping = start > 0;
                start
            }
        };

        file.seek(SeekFrom::Start(start))?;
        let mut chunk = Vec::new();
        file.take(len - start).read_to_end(&mut chunk)?;
        let consumed = self.take_lines(&chunk, sid);

        self.last_seen = Some(seen(&metadata));
        self.offset = start + consumed as u64;
        Ok(chunk.len() as u64)
    }

    /// Takes the titles from the complete lines of `chunk` and returns how many of its bytes are
    /// done with; the rest is a line still being written, read again next time.
    fn take_lines(&mut self, chunk: &[u8], sid: &str) -> usize {
        let mut done = 0;
        if self.skipping {
            match chunk.iter().position(|&byte| byte == b'\n') {
                Some(end) => {
                    done = end + 1;
                    self.skipping = false;
                }
                None => return chunk.len(),
            }
        }
        let rest = &chunk[done..];
        let complete = rest
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |end| end + 1);
        for line in rest[..complete].split(|&byte| byte == b'\n') {
            self.take_line(line, sid);
        }
        done += complete;
        if chunk.len() - done > LINE_LIMIT {
            self.skipping = true;
            chunk.len()
        } else {
            done
        }
    }

    fn take_line(&mut self, line: &[u8], sid: &str) {
        if line.len() > LINE_LIMIT
            || !(contains(line, CUSTOM_TITLE.as_bytes())
                || contains(line, AUTOMATIC_TITLE.as_bytes()))
        {
            return;
        }
        let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        if object.get("sessionId").and_then(Value::as_str) != Some(sid) {
            return;
        }
        let (field, title) = match object.get("type").and_then(Value::as_str) {
            Some(CUSTOM_TITLE) => ("customTitle", &mut self.titles.custom),
            Some(AUTOMATIC_TITLE) => ("aiTitle", &mut self.titles.automatic),
            _ => return,
        };
        if let Some(text) = object.get(field).and_then(Value::as_str) {
            *title = clean(text);
        }
    }
}

fn seen(metadata: &fs::Metadata) -> Seen {
    (metadata.len(), metadata.modified().ok())
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// The title without control chars and surrounding whitespace, cut to `TITLE_CHARS` chars;
/// `None` when nothing is left.
fn clean(text: &str) -> Option<String> {
    let without_controls: String = text.chars().filter(|c| !c.is_control()).collect();
    let title: String = without_controls.trim().chars().take(TITLE_CHARS).collect();
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::{BufWriter, Write};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use rustix::fs::{CWD, FileType, mknodat};
    use rustix::io::Errno;
    use tempfile::TempDir;

    use super::*;

    const SID: &str = "sid-1";

    fn custom(title: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"type": "custom-title", "customTitle": title, "sessionId": SID})
        )
    }

    fn automatic(title: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"type": "ai-title", "aiTitle": title, "sessionId": SID})
        )
    }

    fn filler() -> String {
        format!(
            "{}\n",
            serde_json::json!({"type": "user", "message": "secret conversation", "sessionId": SID})
        )
    }

    /// Filler lines of at least `bytes` bytes in total.
    fn filler_of(bytes: u64) -> String {
        let line = filler();
        line.repeat(usize::try_from(bytes).unwrap() / line.len() + 1)
    }

    struct Fixture {
        dir: TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
            }
        }

        fn path(&self) -> PathBuf {
            self.dir.path().join(format!("{SID}.jsonl"))
        }

        fn write(&self, content: &str) {
            fs::write(self.path(), content).unwrap();
        }

        fn append(&self, content: &str) {
            let mut file = OpenOptions::new().append(true).open(self.path()).unwrap();
            file.write_all(content.as_bytes()).unwrap();
        }

        fn transcript(&self) -> Transcript {
            Transcript::new(self.path())
        }
    }

    fn titles(custom: Option<&str>, automatic: Option<&str>) -> TranscriptTitles {
        TranscriptTitles {
            custom: custom.map(str::to_owned),
            automatic: automatic.map(str::to_owned),
        }
    }

    #[test]
    fn the_last_custom_title_wins_and_the_automatic_title_is_kept_beside_it() {
        let fixture = Fixture::new();
        fixture.write(&format!(
            "{}{}{}{}{}",
            custom("First"),
            filler(),
            automatic("Automatic"),
            custom("Second"),
            filler()
        ));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();
        assert_eq!(
            transcript.titles(),
            &titles(Some("Second"), Some("Automatic"))
        );
    }

    #[test]
    fn lines_off_the_known_form_give_no_title() {
        let other_session = format!(
            "{}\n",
            serde_json::json!({"type": "custom-title", "customTitle": "Other", "sessionId": "sid-2"})
        );
        let malformed = [
            other_session.as_str(),
            "{\"type\":\"custom-title\",\"customTitle\":7,\"sessionId\":\"sid-1\"}\n",
            "{\"type\":\"custom-title\",\"customTitle\":null,\"sessionId\":\"sid-1\"}\n",
            "{\"type\":\"custom-title\",\"customTitle\":{\"a\":1},\"sessionId\":\"sid-1\"}\n",
            "{\"type\":[\"custom-title\"],\"customTitle\":\"Typed\",\"sessionId\":\"sid-1\"}\n",
            "custom-title secret conversation, not JSON\n",
            "[{\"type\":\"ai-title\",\"aiTitle\":\"Array\",\"sessionId\":\"sid-1\"}]\n",
            "",
        ];
        for content in malformed {
            let fixture = Fixture::new();
            fixture.write(content);
            let mut transcript = fixture.transcript();
            assert!(transcript.refresh(SID).is_ok());
            assert_eq!(transcript.titles(), &TranscriptTitles::default());
        }
    }

    #[test]
    fn a_title_line_cut_in_the_middle_counts_once_it_is_complete() {
        let fixture = Fixture::new();
        let line = custom("Complete");
        let (head, tail) = line.split_at(line.len() / 2);
        fixture.write(&format!("{}{head}", filler()));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();
        assert_eq!(transcript.titles(), &TranscriptTitles::default());

        fixture.append(tail);
        transcript.refresh(SID).unwrap();
        assert_eq!(transcript.titles(), &titles(Some("Complete"), None));
    }

    #[test]
    fn titles_are_cleaned_and_cut() {
        let fixture = Fixture::new();
        let long = "é".repeat(TITLE_CHARS + 50);
        fixture.write(&format!(
            "{}{}",
            custom("  Bell\u{7}and\nnew\tline \u{1b}[31m "),
            automatic(&long)
        ));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();
        assert_eq!(
            transcript.titles().custom.as_deref(),
            Some("Bellandnewline [31m")
        );
        assert_eq!(transcript.titles().automatic, Some("é".repeat(TITLE_CHARS)));
    }

    #[test]
    fn a_blank_last_custom_title_clears_it() {
        let fixture = Fixture::new();
        fixture.write(&format!("{}{}", custom("Named"), custom(" \u{7} ")));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();
        assert_eq!(transcript.titles(), &TranscriptTitles::default());
    }

    #[test]
    fn a_big_file_is_read_only_at_its_end() {
        let fixture = Fixture::new();
        {
            let mut file = BufWriter::new(File::create(fixture.path()).unwrap());
            file.write_all(custom("Near the start").as_bytes()).unwrap();
            file.write_all(filler_of(3 * FIRST_READ_BYTES).as_bytes())
                .unwrap();
            file.write_all(custom("At the end").as_bytes()).unwrap();
            file.flush().unwrap();
        }
        let mut transcript = fixture.transcript();
        let read = transcript.refresh(SID).unwrap();
        assert!(read <= FIRST_READ_BYTES);
        assert_eq!(transcript.titles(), &titles(Some("At the end"), None));
    }

    #[test]
    fn appended_lines_are_read_on_the_next_refresh() {
        let fixture = Fixture::new();
        fixture.write(&format!("{}{}", filler(), custom("Before")));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();

        let appended = format!("{}{}", filler(), automatic("After"));
        fixture.append(&appended);
        assert_eq!(transcript.refresh(SID).unwrap(), appended.len() as u64);
        assert_eq!(transcript.titles(), &titles(Some("Before"), Some("After")));
    }

    #[test]
    fn more_appended_than_the_bound_is_read_only_at_the_new_end() {
        let fixture = Fixture::new();
        fixture.write(&format!("{}{}", custom("Before"), automatic("Automatic")));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();

        fixture.append(&format!(
            "{}{}",
            filler_of(APPENDED_READ_BYTES + 1024),
            custom("After")
        ));
        let read = transcript.refresh(SID).unwrap();
        assert!(read <= APPENDED_READ_BYTES);
        assert_eq!(
            transcript.titles(),
            &titles(Some("After"), Some("Automatic"))
        );
    }

    #[test]
    fn an_unchanged_file_is_not_read_again() {
        let fixture = Fixture::new();
        fixture.write(&custom("Named"));
        let mut transcript = fixture.transcript();
        assert!(transcript.refresh(SID).unwrap() > 0);

        let is_root = rustix::process::geteuid().is_root();
        if !is_root {
            fs::set_permissions(fixture.path(), fs::Permissions::from_mode(0o000)).unwrap();
        }
        assert_eq!(transcript.refresh(SID).unwrap(), 0);
        assert_eq!(transcript.titles(), &titles(Some("Named"), None));
    }

    #[test]
    fn a_file_that_became_smaller_is_read_again_from_its_end() {
        let fixture = Fixture::new();
        fixture.write(&format!(
            "{}{}{}",
            filler(),
            custom("Old"),
            automatic("Old automatic")
        ));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();

        fixture.write(&custom("New"));
        transcript.refresh(SID).unwrap();
        assert_eq!(transcript.titles(), &titles(Some("New"), None));
    }

    #[test]
    fn a_line_longer_than_the_limit_is_not_used() {
        let fixture = Fixture::new();
        let long = custom(&format!("Long {}", "x".repeat(LINE_LIMIT)));
        fixture.write(&format!("{}{long}", custom("Short")));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();
        assert_eq!(transcript.titles(), &titles(Some("Short"), None));

        fixture.append(&custom("Later"));
        transcript.refresh(SID).unwrap();
        assert_eq!(transcript.titles(), &titles(Some("Later"), None));
    }

    #[test]
    fn a_line_longer_than_the_limit_still_being_written_is_skipped() {
        let fixture = Fixture::new();
        let long = custom(&format!("Long {}", "x".repeat(2 * LINE_LIMIT)));
        let (head, tail) = long.split_at(LINE_LIMIT + 100);
        fixture.write(&format!("{}{head}", custom("Short")));
        let mut transcript = fixture.transcript();
        transcript.refresh(SID).unwrap();
        assert_eq!(transcript.titles(), &titles(Some("Short"), None));

        fixture.append(&format!("{tail}{}", automatic("Later")));
        let read = transcript.refresh(SID).unwrap();
        assert_eq!(read, (tail.len() + automatic("Later").len()) as u64);
        assert_eq!(transcript.titles(), &titles(Some("Short"), Some("Later")));
    }

    #[test]
    fn a_missing_file_is_not_found() {
        let fixture = Fixture::new();
        let error = fixture.transcript().refresh(SID).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_directory_is_rejected() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.path()).unwrap();
        let mut transcript = fixture.transcript();
        assert!(transcript.refresh(SID).is_err());
        assert_eq!(transcript.titles(), &TranscriptTitles::default());
    }

    #[test]
    fn a_fifo_is_rejected_without_blocking() {
        let fixture = Fixture::new();
        mknodat(
            CWD,
            fixture.path(),
            FileType::Fifo,
            Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        let mut transcript = fixture.transcript();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = transcript.refresh(SID);
            sender.send((result, transcript.titles().clone())).unwrap();
        });
        let (result, titles) = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        let error = result.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "not a regular file");
        assert_eq!(titles, TranscriptTitles::default());
    }

    #[test]
    fn a_symlink_as_the_transcript_is_not_followed() {
        let fixture = Fixture::new();
        let target = fixture.dir.path().join("elsewhere.jsonl");
        fs::write(&target, custom("Linked")).unwrap();
        symlink(&target, fixture.path()).unwrap();
        let mut transcript = fixture.transcript();
        let error = transcript.refresh(SID).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(error.raw_os_error(), Some(Errno::LOOP.raw_os_error()));
        assert_eq!(transcript.titles(), &TranscriptTitles::default());
    }

    struct FailingOpener;

    impl Opener for FailingOpener {
        fn open(&self, _path: &Path) -> io::Result<File> {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "fixed"))
        }
    }

    #[test]
    fn the_given_opener_opens_the_transcript() {
        let fixture = Fixture::new();
        fixture.write(&custom("Named"));
        let mut transcript = Transcript::with_opener(fixture.path(), Arc::new(FailingOpener));
        let error = transcript.refresh(SID).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(error.to_string(), "fixed");
        assert_eq!(transcript.titles(), &TranscriptTitles::default());
    }

    #[test]
    fn a_missing_projects_directory_has_no_project_directories() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            project_dirs(&dir.path().join("missing")).unwrap(),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn find_looks_through_the_project_directories_in_order() {
        let projects = tempfile::tempdir().unwrap();
        for name in ["b-project", "a-project"] {
            fs::create_dir(projects.path().join(name)).unwrap();
        }
        fs::write(projects.path().join("not-a-project.jsonl"), "").unwrap();
        let dirs = project_dirs(projects.path()).unwrap();
        assert_eq!(
            dirs,
            vec![
                projects.path().join("a-project"),
                projects.path().join("b-project")
            ]
        );
        assert_eq!(find(&dirs, SID), None);

        let transcript = projects
            .path()
            .join("b-project")
            .join(format!("{SID}.jsonl"));
        fs::write(&transcript, custom("Named")).unwrap();
        assert_eq!(find(&dirs, SID), Some(transcript));
    }
}
