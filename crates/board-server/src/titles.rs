//! Keeps the titles that Claude Code gives the sessions the board lists.
//!
//! The transcripts are read by a background task on a thread meant for blocking, never under the
//! board lock and never while a request is answered: the views only look the titles up in memory.
//! Nothing is stored; the titles are read again after the server restarts.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use board_core::transcript::{
    Filesystem, Opener, Transcript, TranscriptTitles, find, project_dirs,
};
use tokio_util::sync::CancellationToken;

use crate::error::{Error, chain};
use crate::state::{AppState, Locked};

/// How often the transcripts are looked at.
pub(crate) const PASS_INTERVAL: Duration = Duration::from_secs(2);

/// The titles of the sessions, as the views show them.
#[derive(Debug, Default)]
pub(crate) struct Titles(Mutex<HashMap<String, TranscriptTitles>>);

impl Titles {
    /// The titles known of the session, none if it has none.
    pub fn get(&self, sid: &str) -> TranscriptTitles {
        self.lock().get(sid).cloned().unwrap_or_default()
    }

    /// Whether a transcript of the session has been found. One found for an ended session is not
    /// looked for again, so it may be gone.
    pub fn has_conversation(&self, sid: &str) -> bool {
        self.lock().contains_key(sid)
    }

    /// Makes `titles` the titles of every session with a transcript.
    pub fn replace(&self, titles: HashMap<String, TranscriptTitles>) {
        *self.lock() = titles;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, TranscriptTitles>> {
        // The map is replaced whole, so a holder that panicked left nothing half-done behind.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads the transcripts every `interval` until the server stops, and keeps the titles in `state`.
pub(crate) async fn keep_forever(
    state: Arc<AppState>,
    interval: Duration,
    shutdown: CancellationToken,
) {
    keep_forever_with(state, interval, shutdown, Arc::new(Filesystem)).await;
}

/// As [`keep_forever`], with the transcripts opened by `opener`.
pub(crate) async fn keep_forever_with(
    state: Arc<AppState>,
    interval: Duration,
    shutdown: CancellationToken,
    opener: Arc<dyn Opener>,
) {
    let mut follower = Follower::new(state.config.projects_dir.clone(), opener);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(interval) => {}
        }
        let sessions = match state.with_lock(listed_sessions).await {
            Ok(sessions) => sessions,
            Err(error) => {
                tracing::error!(
                    "cannot list the sessions to read their titles:\n{}",
                    chain(&error)
                );
                continue;
            }
        };
        let pass = tokio::task::spawn_blocking(move || {
            follower.pass(&sessions);
            follower
        })
        .await;
        follower = match pass {
            Ok(follower) => follower,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            // The runtime is shutting down.
            Err(_) => return,
        };
        state.titles.replace(follower.titles());
    }
}

/// The sessions with a readable board, and whether each runs. Only this runs under the board
/// lock; no file of the projects directory is touched here.
fn listed_sessions(locked: &mut Locked<'_>) -> Result<Vec<(String, bool)>, Error> {
    let mut sessions = Vec::new();
    for (sid, board) in locked.all_boards()? {
        if board.is_err() {
            continue;
        }
        let live = locked.store().is_live(&sid).unwrap_or(true);
        sessions.push((sid, live));
    }
    Ok(sessions)
}

/// What is known of one session's transcript.
#[derive(Default)]
struct Followed {
    transcript: Option<Transcript>,
    /// Whether the transcript was read since the session ended, which is all that an ended
    /// session is read for.
    read_since_ended: bool,
}

/// Follows the transcripts of the listed sessions from one pass to the next.
struct Follower {
    projects_dir: PathBuf,
    opener: Arc<dyn Opener>,
    followed: HashMap<String, Followed>,
    /// The sessions whose unreadable transcript was logged.
    logged: HashSet<String>,
    listing_logged: bool,
}

impl Follower {
    fn new(projects_dir: PathBuf, opener: Arc<dyn Opener>) -> Self {
        Self {
            projects_dir,
            opener,
            followed: HashMap::new(),
            logged: HashSet::new(),
            listing_logged: false,
        }
    }

    /// Reads what is new in the transcripts of the `sessions`, each with whether it is live, and
    /// forgets every other session.
    fn pass(&mut self, sessions: &[(String, bool)]) {
        let listed: HashSet<&str> = sessions.iter().map(|(sid, _)| sid.as_str()).collect();
        self.followed.retain(|sid, _| listed.contains(sid.as_str()));
        self.logged.retain(|sid| listed.contains(sid.as_str()));

        let mut dirs = None;
        for (sid, live) in sessions {
            let mut followed = self.followed.remove(sid).unwrap_or_default();
            if *live {
                followed.read_since_ended = false;
            }
            if *live || !followed.read_since_ended {
                self.read(sid, &mut followed, &mut dirs);
                followed.read_since_ended = !live;
            }
            self.followed.insert(sid.clone(), followed);
        }
    }

    /// The title of every session that has a transcript.
    fn titles(&self) -> HashMap<String, TranscriptTitles> {
        self.followed
            .iter()
            .filter_map(|(sid, followed)| {
                let transcript = followed.transcript.as_ref()?;
                Some((sid.clone(), transcript.titles().clone()))
            })
            .collect()
    }

    /// Refreshes the transcript of the session, finding it first if it is not known, and again
    /// if it vanished. `dirs` holds the project directories once they were listed in this pass.
    fn read(&mut self, sid: &str, followed: &mut Followed, dirs: &mut Option<Vec<PathBuf>>) {
        let mut just_found = false;
        loop {
            if followed.transcript.is_none() {
                followed.transcript = self.find(sid, dirs);
                just_found = true;
            }
            let Some(transcript) = followed.transcript.as_mut() else {
                return;
            };
            match transcript.refresh(sid) {
                Ok(_) => return,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    followed.transcript = None;
                    if just_found {
                        return;
                    }
                }
                Err(error) => {
                    followed.transcript = None;
                    self.report(sid, &error);
                    return;
                }
            }
        }
    }

    fn find(&mut self, sid: &str, dirs: &mut Option<Vec<PathBuf>>) -> Option<Transcript> {
        let dirs = dirs.get_or_insert_with(|| self.list_project_dirs());
        let path = find(dirs, sid)?;
        Some(Transcript::with_opener(path, Arc::clone(&self.opener)))
    }

    fn list_project_dirs(&mut self) -> Vec<PathBuf> {
        match project_dirs(&self.projects_dir) {
            Ok(dirs) => dirs,
            Err(error) => {
                if !self.listing_logged {
                    self.listing_logged = true;
                    tracing::warn!("cannot list Claude Code's projects directory: {error}");
                }
                Vec::new()
            }
        }
    }

    /// Logs why a transcript cannot be read, once for the session. Only the error is logged, as
    /// a transcript is the user's conversation.
    fn report(&mut self, sid: &str, error: &io::Error) {
        if self.logged.insert(sid.to_owned()) {
            tracing::warn!("cannot read the transcript of session {sid}: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs::{self, File, OpenOptions};
    use std::io::Write;
    use std::net::SocketAddr;
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Instant;

    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Method, Request, StatusCode, header};
    use board_core::config::{
        Config, PushSettings, StartSettings, TaskActivitySetting, UsageSettings,
    };
    use board_core::json::to_file_text;
    use board_core::listen::ListenAddresses;
    use tower::ServiceExt;

    use super::*;
    use crate::App;

    const SID: &str = "sid-1";

    struct Projects {
        dir: tempfile::TempDir,
    }

    impl Projects {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
            }
        }

        fn follower(&self) -> Follower {
            Follower::new(self.dir.path().join("projects"), Arc::new(Filesystem))
        }

        fn transcript(&self, project: &str, sid: &str) -> PathBuf {
            let dir = self.dir.path().join("projects").join(project);
            fs::create_dir_all(&dir).unwrap();
            dir.join(format!("{sid}.jsonl"))
        }

        fn append(&self, project: &str, sid: &str, line: &serde_json::Value) {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.transcript(project, sid))
                .unwrap();
            writeln!(file, "{line}").unwrap();
        }

        fn rename(&self, project: &str, sid: &str, title: &str) {
            self.append(
                project,
                sid,
                &serde_json::json!({"type": "custom-title", "customTitle": title, "sessionId": sid}),
            );
        }
    }

    fn live(sid: &str) -> Vec<(String, bool)> {
        vec![(sid.to_owned(), true)]
    }

    fn ended(sid: &str) -> Vec<(String, bool)> {
        vec![(sid.to_owned(), false)]
    }

    fn custom_of(follower: &Follower, sid: &str) -> Option<String> {
        follower.titles().get(sid)?.custom.clone()
    }

    #[test]
    fn a_rename_of_a_live_session_is_picked_up_on_the_next_pass() {
        let projects = Projects::new();
        let mut follower = projects.follower();
        projects.rename("p", SID, "First");
        follower.pass(&live(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("First"));

        projects.rename("p", SID, "Second");
        follower.pass(&live(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("Second"));
    }

    #[test]
    fn a_session_that_has_ended_is_read_once_until_it_is_live_again() {
        let projects = Projects::new();
        let mut follower = projects.follower();
        projects.rename("p", SID, "First");
        follower.pass(&ended(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("First"));

        projects.rename("p", SID, "Second");
        follower.pass(&ended(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("First"));

        follower.pass(&live(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("Second"));

        projects.rename("p", SID, "Third");
        follower.pass(&ended(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("Third"));
        projects.rename("p", SID, "Fourth");
        follower.pass(&ended(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("Third"));
    }

    #[test]
    fn a_transcript_moved_to_another_project_directory_is_found_again() {
        let projects = Projects::new();
        let mut follower = projects.follower();
        projects.rename("old", SID, "Moved");
        follower.pass(&live(SID));

        let new = projects.transcript("new", SID);
        fs::rename(projects.transcript("old", SID), &new).unwrap();
        projects.rename("new", SID, "Renamed");
        follower.pass(&live(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("Renamed"));
    }

    #[test]
    fn a_missing_projects_directory_gives_no_titles() {
        let projects = Projects::new();
        let mut follower = projects.follower();
        follower.pass(&live(SID));
        assert!(follower.titles().is_empty());
    }

    #[test]
    fn a_session_without_a_transcript_has_no_titles_until_it_gets_one() {
        let projects = Projects::new();
        let mut follower = projects.follower();
        projects.rename("p", "other", "Other");
        follower.pass(&live(SID));
        assert!(follower.titles().is_empty());

        projects.rename("p", SID, "Late");
        follower.pass(&live(SID));
        assert_eq!(custom_of(&follower, SID).as_deref(), Some("Late"));
    }

    #[test]
    fn a_session_that_is_no_longer_listed_is_forgotten() {
        let projects = Projects::new();
        let mut follower = projects.follower();
        projects.rename("p", SID, "Gone");
        follower.pass(&live(SID));
        assert!(follower.titles().contains_key(SID));

        follower.pass(&[]);
        assert!(follower.titles().is_empty());
        assert!(follower.followed.is_empty());
    }

    #[test]
    fn a_transcript_that_cannot_be_read_is_logged_once_and_gives_no_titles() {
        let projects = Projects::new();
        let mut follower = projects.follower();
        let path = projects.transcript("p", SID);
        fs::create_dir(&path).unwrap();
        follower.pass(&live(SID));
        // A directory is not a transcript: it is found, and refused as not a regular file.
        assert!(follower.titles().is_empty());
        assert!(follower.logged.contains(SID));

        follower.pass(&[]);
        assert!(follower.logged.is_empty());
    }

    #[test]
    fn the_titles_are_shared_with_the_views_and_replaced_whole() {
        let titles = Titles::default();
        assert_eq!(titles.get(SID), TranscriptTitles::default());
        let known = TranscriptTitles {
            custom: Some("Custom".to_owned()),
            automatic: None,
        };
        titles.replace(HashMap::from([(SID.to_owned(), known.clone())]));
        assert_eq!(titles.get(SID), known);
        titles.replace(HashMap::new());
        assert_eq!(titles.get(SID), TranscriptTitles::default());
    }

    /// Opens nothing: it reports that it was called, waits until it is released, and fails.
    struct StallingOpener {
        held: mpsc::Sender<()>,
        released: Mutex<mpsc::Receiver<()>>,
    }

    impl Opener for StallingOpener {
        fn open(&self, _path: &Path) -> io::Result<File> {
            self.held.send(()).unwrap();
            let released = self.released.lock().unwrap();
            released
                .recv_timeout(Duration::from_secs(10))
                .map_err(|error| io::Error::other(error.to_string()))?;
            Err(io::Error::other("released"))
        }
    }

    async fn answered_within(app: &App, method: Method, path: &str, body: Body) -> StatusCode {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "127.0.0.1:47433")
            .header(header::CONTENT_TYPE, "application/json")
            .body(body)
            .unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 47434))));
        let started = Instant::now();
        let response =
            tokio::time::timeout(Duration::from_millis(500), app.router().oneshot(request))
                .await
                .unwrap_or_else(|_| panic!("{path} was not answered within 500 ms"))
                .unwrap();
        assert!(started.elapsed() < Duration::from_millis(500));
        response.status()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_read_that_is_held_up_holds_up_neither_the_board_poll_nor_a_board_write() {
        let projects = Projects::new();
        let state_dir = projects.dir.path().join("state");
        let boards = state_dir.join("boards");
        fs::create_dir_all(&boards).unwrap();
        fs::write(
            boards.join(format!("{SID}.json")),
            to_file_text(&serde_json::json!({
                "version": 1, "seq": 1, "session": {}, "items": {}, "deliveries": {},
            })),
        )
        .unwrap();
        let lifelines = state_dir.join("lifelines");
        fs::create_dir_all(&lifelines).unwrap();
        let lifeline = File::create(lifelines.join(SID)).unwrap();
        lifeline.try_lock().unwrap();
        projects.rename("p", SID, "Renamed");

        let app = App::new(Config {
            state_dir,
            port: 47433,
            projects_dir: projects.dir.path().join("projects"),
            deploy_owners: BTreeSet::new(),
            listen: ListenAddresses::default(),
            control_sockets: None,
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(projects.dir.path().join("private"))),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
        });
        let (held, is_held) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let stalling = StallingOpener {
            held,
            released: Mutex::new(released),
        };
        let shutdown = app.shutdown().clone();
        let task = tokio::spawn(keep_forever_with(
            Arc::clone(&app.state),
            Duration::from_millis(20),
            shutdown.clone(),
            Arc::new(stalling),
        ));

        tokio::task::spawn_blocking(move || is_held.recv_timeout(Duration::from_secs(10)))
            .await
            .unwrap()
            .expect("the transcript is opened");

        let polled = answered_within(&app, Method::GET, "/api/board", Body::empty()).await;
        assert_eq!(polled, StatusCode::OK);
        let written = answered_within(
            &app,
            Method::POST,
            &format!("/api/sessions/{SID}/archived"),
            Body::from("{}"),
        )
        .await;
        assert_eq!(written, StatusCode::OK);

        release.send(()).unwrap();
        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .expect("the task stops")
            .unwrap();
        drop(lifeline);
    }
}
