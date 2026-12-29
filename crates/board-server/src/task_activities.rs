//! What the agents of each session do for the tasks of its plan, by session id.
//!
//! It is held in memory and in one file for each session in the private directory, from which a
//! restarted server takes it up again. Nothing here fails an event: what cannot be written is held
//! in memory only.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use board_core::config::TaskActivitySetting;
use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};
use board_core::session_event::SessionEvent;
use board_core::store::Store;
use board_core::task_activity::{
    ActivityPlan, Cursor, FilesAndCommands, PlanSummary, TaskActivity, TaskId, Timeline,
};

const DIRECTORY: &str = "timelines";
const EXTENSION: &str = ".jsonl";

/// A file is written anew once it has more lines than this for each entry that is kept, and
/// [`SPARE_LINES`]. A new one has at most two, so many events pass until the next time.
const LINES_FOR_EACH_KEPT: usize = 3;
const SPARE_LINES: usize = 500;

/// The task activities, behind a lock of its own. It is never held across an await and never takes
/// the board-write lock, so that lock may be held while taking it. Every method may work on files,
/// so it is called on a thread meant for blocking.
pub(crate) struct TaskActivities {
    setting: TaskActivitySetting,
    /// Where the files are, also while the setting is off and none is made.
    directory: Option<PrivateDirectory>,
    sessions: Mutex<Sessions>,
}

/// Where the work of a phase, and of a task in it, was done, as far as that is known.
pub(crate) struct Workspaces {
    pub phase: Option<PathBuf>,
    pub task: Option<PathBuf>,
}

struct Sessions {
    /// The sessions that had a board when the server started, of which it may have missed events;
    /// `None` when that is not known.
    known_at_start: Option<HashSet<String>>,
    kept: HashMap<String, Session>,
}

impl Sessions {
    fn may_have_missed_events(&self, sid: &str) -> bool {
        self.known_at_start
            .as_ref()
            .is_none_or(|known| known.contains(sid))
    }
}

struct Session {
    activity: TaskActivity,
    file: TimelineFile,
    /// The latest one asked for, with its plan, until the next event.
    summary: Option<(ActivityPlan, Arc<PlanSummary>)>,
}

/// What is known of the file of a session.
#[derive(Default)]
struct TimelineFile {
    lines: usize,
    /// Whether its last line was cut off by a crash.
    ends_torn: bool,
    /// Whether it lacks lines, so that it has to be written anew.
    is_behind: bool,
    has_failed: bool,
}

impl TaskActivities {
    /// Removes the files that are not needed any more: those of sessions without a board, or every
    /// one while the setting is off.
    pub fn open(
        private_directory: Option<&Path>,
        setting: TaskActivitySetting,
        store: &Store,
    ) -> Self {
        let known_at_start = match store.board_sids() {
            Ok(sids) => Some(sids.into_iter().collect::<HashSet<_>>()),
            Err(error) => {
                tracing::warn!("cannot tell which sessions have a board: {error}");
                None
            }
        };
        let directory =
            private_directory.map(|path| PrivateDirectory::new(path).subdirectory(DIRECTORY));
        if let Some(directory) = &directory {
            match (setting, &known_at_start) {
                (TaskActivitySetting::Off, _) => remove_files(directory, |_| true),
                (TaskActivitySetting::Full, Some(known)) => remove_files(directory, |name| {
                    !name
                        .strip_suffix(EXTENSION)
                        .is_some_and(|sid| known.contains(sid))
                }),
                (TaskActivitySetting::Full, None) => {}
            }
        }
        Self {
            setting,
            directory,
            sessions: Mutex::new(Sessions {
                known_at_start,
                kept: HashMap::new(),
            }),
        }
    }

    /// Takes in an event of the session.
    pub fn record(&self, sid: &str, event: &SessionEvent) {
        let keeps = match self.setting {
            TaskActivitySetting::Full => FilesAndCommands::Keep,
            TaskActivitySetting::Off => FilesAndCommands::Drop,
        };
        let mut sessions = self.sessions();
        let session = self.session(&mut sessions, sid);
        session.summary = None;
        session.activity.record(event, keeps);
        match self.files() {
            Some(files) => session.write(files, sid),
            None => session.activity.skip_lines(),
        }
    }

    /// Forgets the session and removes its file.
    pub fn remove(&self, sid: &str) {
        let mut sessions = self.sessions();
        sessions.kept.remove(sid);
        if let Some(known) = &mut sessions.known_at_start {
            known.remove(sid);
        }
        if let Some(directory) = &self.directory
            && let Err(error) = directory.remove(&file_name(sid))
        {
            tracing::warn!("cannot remove the task activity of session {sid}: {error}");
        }
    }

    /// Gives the session `to` what is held of the session `from`, which it goes on from, in place
    /// of its own. The file of `from` is left, for [`Self::remove`] to take away.
    pub fn hand_over(&self, from: &str, to: &str) {
        let mut sessions = self.sessions();
        // Read first if it was not yet.
        self.session(&mut sessions, from);
        let Some(mut session) = sessions.kept.remove(from) else {
            return;
        };
        if let Some(files) = self.files()
            && let Err(error) = session.write_anew(files, &file_name(to))
        {
            session.file.fail(to, &error);
        }
        sessions.kept.insert(to.to_owned(), session);
    }

    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        // A request that panicked elsewhere leaves at most one event half taken in, and the file
        // is only ever added to or replaced whole.
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The directory of the files, if any are kept.
    fn files(&self) -> Option<&PrivateDirectory> {
        self.directory
            .as_ref()
            .filter(|_| self.setting == TaskActivitySetting::Full)
    }

    /// The session, which is read from its file when it is first asked for.
    fn session<'a>(&self, sessions: &'a mut Sessions, sid: &str) -> &'a mut Session {
        let may_have_missed_events = sessions.may_have_missed_events(sid);
        sessions
            .kept
            .entry(sid.to_owned())
            .or_insert_with(|| Session::read(self.files(), sid, may_have_missed_events))
    }
}

/// The questions. They may read the file of a session, but make none.
impl TaskActivities {
    /// What is told of every task and phase of `plan`. It is kept until the next event of the
    /// session, so it may be asked for often.
    pub fn summary(&self, sid: &str, plan: &ActivityPlan) -> Arc<PlanSummary> {
        let mut sessions = self.sessions();
        let session = self.session(&mut sessions, sid);
        if let Some((known, summary)) = &session.summary
            && known == plan
        {
            return Arc::clone(summary);
        }
        let summary = Arc::new(session.activity.with_plan(plan).summary());
        session.summary = Some((plan.clone(), Arc::clone(&summary)));
        summary
    }

    /// The folded lines of a task, the latest ones or those before `cursor`.
    pub fn timeline(
        &self,
        sid: &str,
        plan: &ActivityPlan,
        task: &TaskId,
        cursor: Option<Cursor>,
    ) -> Timeline {
        let mut sessions = self.sessions();
        self.session(&mut sessions, sid)
            .activity
            .with_plan(plan)
            .timeline(task, cursor)
    }

    /// The workspaces that agents used for `phase` of `plan`, and for its task `task`.
    pub fn workspaces(
        &self,
        sid: &str,
        plan: &ActivityPlan,
        phase: &str,
        task: Option<&TaskId>,
    ) -> Workspaces {
        let mut sessions = self.sessions();
        let planned = self.session(&mut sessions, sid).activity.with_plan(plan);
        Workspaces {
            phase: planned.workspace_of_phase(phase).map(PathBuf::from),
            task: task.and_then(|task| planned.workspace(task).map(PathBuf::from)),
        }
    }

    /// Whether the setting has the files and commands of the calls dropped.
    pub fn is_off(&self) -> bool {
        self.setting == TaskActivitySetting::Off
    }
}

impl Session {
    fn read(files: Option<&PrivateDirectory>, sid: &str, may_have_missed_events: bool) -> Self {
        let mut file = TimelineFile::default();
        let read = files.map(|files| files.read(&file_name(sid))).transpose();
        let activity = match read {
            Ok(content) => {
                let content = content.flatten().unwrap_or_default();
                let text = String::from_utf8_lossy(&content);
                if !text.is_empty() {
                    file.lines = text.lines().count();
                    file.ends_torn = !text.ends_with('\n');
                    TaskActivity::from_lines(text.lines())
                } else if may_have_missed_events {
                    TaskActivity::begun_anew()
                } else {
                    TaskActivity::default()
                }
            }
            // New entries would take the numbers of those in the file, so that the file cannot be
            // added to.
            Err(error) => {
                file.fail(sid, &error);
                TaskActivity::begun_anew()
            }
        };
        Self {
            activity,
            file,
            summary: None,
        }
    }

    /// Brings the file up to date.
    fn write(&mut self, files: &PrivateDirectory, sid: &str) {
        let name = file_name(sid);
        let written = if self.file.is_behind {
            self.write_anew(files, &name)
        } else {
            self.append(files, &name)
        };
        if let Err(error) = written {
            self.file.fail(sid, &error);
        }
    }

    fn append(
        &mut self,
        files: &PrivateDirectory,
        name: &str,
    ) -> Result<(), PrivateDirectoryError> {
        let lines = self.activity.new_lines();
        if lines.is_empty() {
            return Ok(());
        }
        let mut content = text_of(&lines);
        if self.file.ends_torn {
            content.insert(0, '\n');
        }
        files.append(name, content.as_bytes())?;
        self.file.ends_torn = false;
        self.file.lines += lines.len();
        if self.file.lines > LINES_FOR_EACH_KEPT * self.activity.kept() + SPARE_LINES {
            self.write_anew(files, name)?;
        }
        Ok(())
    }

    fn write_anew(
        &mut self,
        files: &PrivateDirectory,
        name: &str,
    ) -> Result<(), PrivateDirectoryError> {
        let lines = self.activity.all_lines();
        files.write(name, text_of(&lines).as_bytes())?;
        self.file.lines = lines.len();
        self.file.ends_torn = false;
        self.file.is_behind = false;
        Ok(())
    }
}

impl TimelineFile {
    /// Notes that the file could not be read or written, which is logged once.
    fn fail(&mut self, sid: &str, error: &PrivateDirectoryError) {
        self.is_behind = true;
        if !self.has_failed {
            self.has_failed = true;
            tracing::warn!("cannot keep the task activity of session {sid} in its file: {error}");
        }
    }
}

fn file_name(sid: &str) -> String {
    format!("{sid}{EXTENSION}")
}

fn text_of(lines: &[String]) -> String {
    lines
        .iter()
        .flat_map(|line| [line.as_str(), "\n"])
        .collect()
}

fn remove_files(directory: &PrivateDirectory, is_unneeded: impl Fn(&str) -> bool) {
    let names = directory.names().unwrap_or_else(|error| {
        tracing::warn!("cannot look for task activity to remove: {error}");
        Vec::new()
    });
    for name in names.iter().filter(|name| is_unneeded(name)) {
        if let Err(error) = directory.remove(name) {
            tracing::warn!("cannot remove task activity that is not needed any more: {error}");
        }
    }
}

#[cfg(test)]
mod tests;
