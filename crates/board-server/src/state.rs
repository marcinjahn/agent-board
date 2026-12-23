//! What every request shares, and the lock that serialises the work on the boards.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use board_core::board::{Board, Fields, Input, MalformedItem, Presence, displayed_title};
use board_core::config::Config;
use board_core::deploy::{Deploys, HubPresence};
use board_core::events::{EventLog, PendingEvents};
use board_core::store::{ListedBoard, LoadError, Store, StoreError, UnreadableBoard};
use board_core::time::{epoch_seconds, format_millis, format_seconds};
use board_core::views;
use board_session_host::socket_dir::SessionName;
use jiff::Timestamp;
use serde_json::Value;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::activity::Activities;
use crate::addresses::ListenStates;
use crate::ending::Endings;
use crate::error::{Error, chain};
use crate::images;
use crate::images::directory::ImagesDirectory;
use crate::initiative_readings::InitiativeReadings;
use crate::moves::Moves;
use crate::name_check::NameCheckSettings;
use crate::name_check::schedule::NameCheck;
use crate::presence::Listeners;
use crate::prompt_turns::PromptTurns;
use crate::routes::Id;
use crate::start::StartTimings;
use crate::starting::StartingSessions;
use crate::titles::Titles;
use crate::typed_delivery::TypedDeliveries;

pub(crate) struct AppState {
    pub config: Config,
    pub shutdown: CancellationToken,
    pub listen_states: ListenStates,
    pub name_check: NameCheck,
    pub titles: Titles,
    pub initiatives: InitiativeReadings,
    /// The `session-board` that starts sessions; `None` when this server was not told where it
    /// is, and then it cannot start them.
    pub launcher: Option<PathBuf>,
    pub start_timings: StartTimings,
    /// Taken by each start for its whole run, its event record included, so that one runs at a
    /// time; never the board-write lock.
    pub starts: tokio::sync::Mutex<()>,
    /// The relays of the pages' terminals, each counted from its upgrade request until it has
    /// closed its page.
    pub page_relays: TaskTracker,
    pub prompt_turns: PromptTurns,
    pub typed_deliveries: TypedDeliveries,
    /// The starts that succeeded, from which the starting sessions are worked out.
    pub starting: StartingSessions,
    /// Told whenever an automatic PR item was made. It keeps the news for one who is not waiting
    /// yet.
    pub automatic_pr_listed: Notify,
    /// Shared, as its work blocks and so runs on other threads; it has a lock of its own.
    pub images: Arc<ImagesDirectory>,
    events: EventLog,
    boards: Mutex<Boards>,
    listeners: Listeners,
    endings: Endings,
    moves: Moves,
    activities: Activities,
    page_connections: AtomicU64,
}

/// What only the holder of the board-write lock may touch.
struct Boards {
    store: Store,
    unreadable: UnreadableLog,
    /// The inputs the user was reminded of, so each is announced once.
    reminded: HashSet<(String, Input)>,
}

impl AppState {
    /// The state of a server that cannot start sessions until it is given a launcher.
    pub fn new(config: Config, shutdown: CancellationToken, name_check: NameCheckSettings) -> Self {
        Self {
            events: EventLog::new(&config.state_dir),
            boards: Mutex::new(Boards {
                store: Store::new(&config.state_dir),
                unreadable: UnreadableLog::default(),
                reminded: HashSet::new(),
            }),
            listeners: Listeners::new(config.unwatched_after),
            endings: Endings::default(),
            moves: Moves::default(),
            activities: Activities::default(),
            listen_states: ListenStates::new(config.listen.extra()),
            name_check: NameCheck::new(name_check),
            titles: Titles::default(),
            initiatives: InitiativeReadings::default(),
            page_connections: AtomicU64::new(0),
            launcher: None,
            start_timings: StartTimings::default(),
            starts: tokio::sync::Mutex::new(()),
            page_relays: TaskTracker::new(),
            prompt_turns: PromptTurns::default(),
            typed_deliveries: TypedDeliveries::default(),
            starting: StartingSessions::default(),
            automatic_pr_listed: Notify::new(),
            images: Arc::new(ImagesDirectory::new(&config.state_dir)),
            shutdown,
            config,
        }
    }

    /// Starts sessions with `launcher`, waiting as `timings` say.
    #[must_use]
    pub fn starting_with(mut self, launcher: Option<PathBuf>, timings: StartTimings) -> Self {
        self.launcher = launcher;
        self.start_timings = timings;
        self
    }

    pub const fn events(&self) -> &EventLog {
        &self.events
    }

    pub const fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    pub(crate) const fn endings(&self) -> &Endings {
        &self.endings
    }

    /// The number of a new page connection, which no other since the server started has.
    pub fn next_page_connection(&self) -> u64 {
        self.page_connections.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Takes the board-write lock, which serialises every change to the boards.
    pub fn lock(&self) -> Locked<'_> {
        Locked {
            app: self,
            // The authoritative state is on disk, and every change to it is a whole file
            // replaced at once, so a request that panicked leaves nothing half-done behind.
            boards: self.boards.lock().unwrap_or_else(PoisonError::into_inner),
            at: Timestamp::now(),
        }
    }

    /// Runs `work` under the board-write lock on a thread meant for blocking, as the work reads
    /// and writes files.
    pub async fn with_lock<R: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&mut Locked<'_>) -> Result<R, Error> + Send + 'static,
    ) -> Result<R, Error> {
        let app = Arc::clone(self);
        tokio::task::spawn_blocking(move || work(&mut app.lock())).await?
    }
}

/// The boards, while the board-write lock is held, as of the moment it was taken.
pub(crate) struct Locked<'a> {
    app: &'a AppState,
    boards: MutexGuard<'a, Boards>,
    at: Timestamp,
}

impl<'a> Locked<'a> {
    pub fn app(&self) -> &'a AppState {
        self.app
    }

    pub fn at(&self) -> Timestamp {
        self.at
    }

    pub(crate) fn moves(&self) -> &Moves {
        &self.app.moves
    }

    pub(crate) fn activities(&self) -> &Activities {
        &self.app.activities
    }

    /// The moment as the boards store it.
    pub fn stamp(&self) -> String {
        format_seconds(self.at)
    }

    /// Like [`stamp`](Self::stamp), for a time that is compared with those of session events.
    pub fn stamp_millis(&self) -> String {
        format_millis(self.at)
    }

    pub fn store(&self) -> &Store {
        &self.boards.store
    }

    /// The board of a session. A board that cannot be read is logged, once until the reason
    /// changes, however often it is looked at.
    pub fn load(&mut self, sid: &Id) -> Result<Board, LoadError> {
        let loaded = self.boards.store.load(sid.as_str());
        if let Err(LoadError::Unreadable(unreadable)) = &loaded {
            self.report_unreadable(unreadable);
        }
        loaded
    }

    /// Every board, with the reason for one that cannot be read, which is logged as in
    /// [`Locked::load`].
    pub fn all_boards(&mut self) -> Result<Vec<ListedBoard>, StoreError> {
        let boards = self.boards.store.all_boards()?;
        for (_, board) in &boards {
            if let Err(unreadable) = board {
                self.report_unreadable(unreadable);
            }
        }
        Ok(boards)
    }

    fn report_unreadable(&mut self, unreadable: &UnreadableBoard) {
        let file = self.boards.store.board_file(&unreadable.sid);
        self.boards
            .unreadable
            .report(&unreadable.sid, Use::Read, &unreadable.reason, || {
                format!("cannot read {}: {}", file.display(), unreadable.reason)
            });
    }

    /// Logs why a board that was read could not be shown, as `report_unreadable` does.
    pub fn report_unshowable(&mut self, sid: &str, error: &Error) {
        let reason = error.to_string();
        let details = chain(error);
        self.boards.unreadable.report(sid, Use::Read, &reason, || {
            format!("cannot show the board of session {sid}:\n{details}")
        });
    }

    /// Notes that the board of the session can be read again, so a later failure is logged anew.
    pub fn forget_unreadable(&mut self, sid: &str) {
        self.boards.unreadable.clear(sid, Use::Read);
    }

    /// Logs why a board that was read could not be checked for overdue input, as
    /// `report_unreadable` does.
    pub fn report_uncheckable(&mut self, sid: &str, error: &dyn std::error::Error) {
        let reason = error.to_string();
        let details = chain(error);
        self.boards
            .unreadable
            .report(sid, Use::Remind, &reason, || {
                format!("cannot check the board of session {sid} for overdue input:\n{details}")
            });
    }

    /// Notes that the board of the session can be checked again, so a later failure is logged
    /// anew.
    pub fn forget_uncheckable(&mut self, sid: &str) {
        self.boards.unreadable.clear(sid, Use::Remind);
    }

    pub fn was_reminded(&self, sid: &str, input: &Input) -> bool {
        self.boards
            .reminded
            .contains(&(sid.to_owned(), input.clone()))
    }

    pub fn note_reminded(&mut self, sid: &str, input: Input) {
        self.boards.reminded.insert((sid.to_owned(), input));
    }

    /// Writes the board of a session and wakes whoever waits for it to change.
    pub fn save(&self, sid: &str, board: &Board) -> Result<(), StoreError> {
        self.boards.store.save(sid, board)?;
        self.app.listeners.wake(sid);
        Ok(())
    }

    /// Deletes the board of a session with its lifeline and what its events told, and wakes
    /// whoever waits for it to change.
    pub fn delete(&self, sid: &str) -> Result<(), StoreError> {
        self.boards.store.delete_board(sid)?;
        self.session_deleted(sid);
        Ok(())
    }

    /// Forgets what the events of a session told and wakes whoever waits for its board, which has
    /// been deleted.
    pub fn session_deleted(&self, sid: &str) {
        self.app.activities.forget(sid);
        self.app.listeners.wake(sid);
    }

    /// Wakes whoever waits on any board, after an operation that saved boards of its own.
    pub fn wake_all(&self) {
        self.app.listeners.wake_all();
    }

    pub fn record(&self, events: PendingEvents) {
        events.record(&self.app.events, self.at);
    }

    /// The live session whose link names the session host `name`, the one written last when
    /// several do. A session whose lifeline is not held is not live.
    pub fn linked_session(
        &mut self,
        name: &SessionName,
    ) -> Result<Option<LinkedSession>, StoreError> {
        let mut linked = Vec::new();
        for (sid, board) in self.all_boards()? {
            let Ok(board) = board else { continue };
            let Some(link) = board.link().filter(|link| link.name == name.as_str()) else {
                continue;
            };
            if self.store().is_live(&sid)? {
                linked.push((
                    board.seq(),
                    LinkedSession {
                        sid,
                        directory: link.cwd,
                    },
                ));
            }
        }
        Ok(linked
            .into_iter()
            .max_by_key(|(seq, _)| *seq)
            .map(|(_, session)| session))
    }

    /// What is known of a session apart from its board.
    pub fn presence(&self, sid: &str) -> Result<Presence, StoreError> {
        Ok(Presence {
            live: self.boards.store.is_live(sid)?,
            listening: self.app.listeners.is_listening(sid),
            unwatched: self.app.listeners.is_unwatched(sid),
        })
    }

    /// The session as the API shows it.
    pub fn view(&self, sid: &str, board: &Board) -> Result<Fields, Error> {
        let presence = self.presence(sid)?;
        let ending = self.app.endings.shown(sid, presence.live, Instant::now());
        let mut view = board.view(
            sid,
            presence,
            epoch_seconds(self.at),
            self.app.config.redeliver_after,
        )?;
        if let Some(ending) = ending {
            view.insert("ending".to_owned(), ending);
        }
        // All derived here alone: a value stored in a board file is never shown.
        match self.displayed_title(sid, board) {
            Some(title) => view.insert("displayedTitle".to_owned(), Value::String(title)),
            None => view.remove("displayedTitle"),
        };
        match self.app.activities.now(sid) {
            Some(now) => view.insert("derivedNow".to_owned(), serde_json::to_value(now)?),
            None => view.remove("derivedNow"),
        };
        if presence.live && self.can_read_images(board) {
            view.insert("images".to_owned(), Value::Bool(true));
        } else {
            view.remove("images");
        }
        let initiative = board
            .initiative_dir()
            .and_then(|directory| self.app.initiatives.summary(directory));
        let session = board.session();
        let items = board.items().map(|(_, item)| item);
        let to_draw = views::to_draw(&session, items, initiative.is_some());
        for (key, names) in [
            ("views", to_draw),
            ("declaredViews", views::declared(&session)),
        ] {
            if names.is_empty() {
                view.shift_remove(key);
            } else {
                view.insert(key.to_owned(), names.into());
            }
        }
        match initiative {
            Some(summary) => view.insert("initiative".to_owned(), serde_json::to_value(summary)?),
            None => view.shift_remove("initiative"),
        };
        Ok(view)
    }

    /// Whether the session is controllable and runs where the images directory can be read.
    fn can_read_images(&self, board: &Board) -> bool {
        board
            .link()
            .and_then(|link| link.location.parse().ok())
            .is_some_and(|location| images::readable_from(&self.app.config, location))
    }

    /// The title the board shows for the session.
    pub fn displayed_title(&self, sid: &str, board: &Board) -> Option<String> {
        let titles = self.app.titles.get(sid);
        displayed_title(
            titles.custom.as_deref(),
            board.session().title(),
            titles.automatic.as_deref(),
        )
        .map(str::to_owned)
    }

    /// The item as the API shows it, if the board has it.
    pub fn item_view(&self, board: &Board, item_id: &str) -> Result<Option<Fields>, MalformedItem> {
        board.item_view(
            item_id,
            epoch_seconds(self.at),
            self.app.config.redeliver_after,
        )
    }

    pub fn deploys(&self) -> Deploys<'_, impl Fn(&str, &Board) -> HubPresence> {
        // The probe has no way to fail, so a lifeline that cannot be probed is taken for one of a
        // session that does not run.
        let is_live = |sid: &str| {
            self.boards.store.is_live(sid).unwrap_or_else(|error| {
                tracing::warn!("cannot tell whether session {sid} runs: {error}");
                false
            })
        };
        Deploys::new(
            &self.boards.store,
            &self.app.events,
            &self.app.config.deploy_owners,
            self.app.config.redeliver_after,
            move |sid, board| HubPresence {
                listening: self.app.listeners.is_listening(sid),
                between_watchers: self.app.listeners.is_between_watchers(sid, || is_live(sid)),
                takes_deliveries: board.link().is_some_and(|link| link.takes_deliveries)
                    && is_live(sid),
            },
        )
    }
}

/// A live session linked to a session host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkedSession {
    pub sid: String,
    /// The working directory its registration report gave.
    pub directory: String,
}

/// What a board is looked at for, which is logged apart: a board that is read well may still be
/// unfit for another use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Use {
    /// To read it and to show it.
    Read,
    /// To check it for overdue input.
    Remind,
}

/// Why each board could not be put to each use, as last logged, so a board is logged once and not
/// on every look at it.
#[derive(Debug, Default)]
struct UnreadableLog(HashMap<(String, Use), String>);

impl UnreadableLog {
    fn report(&mut self, sid: &str, purpose: Use, reason: &str, message: impl FnOnce() -> String) {
        let key = (sid.to_owned(), purpose);
        if self.0.get(&key).is_none_or(|logged| logged != reason) {
            self.0.insert(key, reason.to_owned());
            tracing::warn!("{}", message());
        }
    }

    fn clear(&mut self, sid: &str, purpose: Use) {
        self.0.remove(&(sid.to_owned(), purpose));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use board_core::config::StartSettings;
    use board_core::listen::ListenAddresses;
    use board_core::transcript::TranscriptTitles;
    use serde_json::json;

    use super::*;
    use crate::ending::{EndingKey, Outcome};
    use crate::handlers::new_board;

    fn app(state: &tempfile::TempDir) -> AppState {
        let config = Config {
            state_dir: state.path().to_owned(),
            port: 7433,
            projects_dir: state.path().join("projects"),
            deploy_owners: BTreeSet::new(),
            redeliver_after: Duration::from_secs(300),
            unwatched_after: Duration::from_secs(60),
            remind_after: None,
            listen: ListenAddresses::default(),
            control_sockets: None,
            search_path: None,
            start: StartSettings::defaults(None),
        };
        AppState::new(
            config,
            CancellationToken::new(),
            NameCheckSettings::default(),
        )
    }

    #[test]
    fn a_session_shows_its_ending_only_while_it_has_one() {
        let state = tempfile::tempdir().unwrap();
        let app = app(&state);
        let board = new_board();
        app.lock().store().save("sid", &board).unwrap();

        let view = app.lock().view("sid", &board).unwrap();
        assert!(!view.contains_key("ending"));

        let key = EndingKey::Session("sid".to_owned());
        app.endings().begin(&key, None);
        let view = app.lock().view("sid", &board).unwrap();
        assert_eq!(view["ending"], json!({ "state": "ending" }));

        // The session does not run, so an ending that is over is no longer shown.
        app.endings().finish(&key, &Outcome::Ended, Instant::now());
        let view = app.lock().view("sid", &board).unwrap();
        assert!(!view.contains_key("ending"));
    }

    fn board_with(session: &serde_json::Value) -> Board {
        Board::from_value(json!({
            "version": board_core::store::BOARD_VERSION,
            "session": session,
            "items": {},
            "deliveries": {},
        }))
        .unwrap()
    }

    #[test]
    fn a_session_shows_the_title_that_is_known_for_it() {
        let state = tempfile::tempdir().unwrap();
        let app = app(&state);
        let board = board_with(&json!({"archived": false, "title": "Own"}));
        app.lock().store().save("sid", &board).unwrap();

        let view = app.lock().view("sid", &board).unwrap();
        assert_eq!(view["displayedTitle"], json!("Own"));

        app.titles.replace(HashMap::from([(
            "sid".to_owned(),
            TranscriptTitles {
                custom: Some("Renamed".to_owned()),
                automatic: Some("Automatic".to_owned()),
            },
        )]));
        let view = app.lock().view("sid", &board).unwrap();
        assert_eq!(view["displayedTitle"], json!("Renamed"));
    }

    #[test]
    fn a_session_without_any_title_has_no_displayed_title_whatever_its_board_holds() {
        let state = tempfile::tempdir().unwrap();
        let app = app(&state);
        let board = board_with(&json!({"archived": false, "displayedTitle": "Stored"}));
        app.lock().store().save("sid", &board).unwrap();

        let view = app.lock().view("sid", &board).unwrap();
        assert!(!view.contains_key("displayedTitle"));
    }
}
