//! What every request shares, and the lock that serialises the work on the boards.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Instant;

use board_core::board::{Board, Fields, Item, displayed_title};
use board_core::config::{Config, PushOff};
use board_core::delivery::Applied;
use board_core::deploy_follow::DeployReadings;
use board_core::deploy_lines::{DeployLines, Deployments};
use board_core::deploy_queue::{DeployQueue, QueueRefusal};
use board_core::derived_state::{SessionActivity, remove_open_dialogs};
use board_core::events::{EventLog, PendingEvents};
use board_core::initiative::Plan;
use board_core::pause;
use board_core::paused_and_silenced::{RESUME_FAILED, RESUMING, ShownPause};
use board_core::store::{ListedBoard, LoadError, Store, StoreError, UnreadableBoard};
use board_core::task_activity::{Cursor, TaskId, Timeline};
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
use crate::callers_record::CallersRecord;
use crate::controllable::Refusal;
use crate::deploy_follow::DeployFollowing;
use crate::deploy_lines::KeptLines;
use crate::deploy_queue::KeptQueue;
use crate::directory_checks::DirectoryChecks;
use crate::ending::Endings;
use crate::error::{Error, chain};
use crate::finishing::FinishingConnections;
use crate::github::ReadTurns;
use crate::handlers::events::DERIVED_STATE;
use crate::hub_start::HubStart;
use crate::images;
use crate::images::directory::ImagesDirectory;
use crate::initiative_readings::InitiativeReadings;
use crate::machine::sampler::KeptMachine;
use crate::moves::Moves;
use crate::name_check::NameCheckSettings;
use crate::name_check::schedule::NameCheck;
use crate::paired_devices::{Clock, PairedDevices};
use crate::plan_answers::PlanAnswers;
use crate::plan_facts::PlanFacts;
use crate::program_checks::ProgramChecks;
use crate::prompt_turns::PromptTurns;
use crate::push::engine::{PushEngine, PushParts, PushUnavailable};
use crate::push::kept::KeptSubscriptions;
use crate::refused_names::RefusedNames;
use crate::repository_reads::{ReadSettings, RepositoryReads};
use crate::resumed_starts::ResumedStarts;
use crate::routes::Id;
use crate::session_hosts::SessionHostTimings;
use crate::session_keys::SessionKeys;
use crate::session_messages::SessionMessages;
use crate::session_runs::SessionRuns;
use crate::start::StartTimings;
use crate::starting::StartingSessions;
use crate::task_activities::TaskActivities;
use crate::task_changes::TaskChanges;
use crate::terminal::SizeArbiters;
use crate::titles::Titles;
use crate::usage::collector::KeptUsage;

/// The time of day by which the requests and the deploy queue go.
#[derive(Clone)]
pub(crate) struct WallClock(pub Arc<dyn Fn() -> Timestamp + Send + Sync>);

impl Default for WallClock {
    fn default() -> Self {
        Self(Arc::new(Timestamp::now))
    }
}

pub(crate) struct AppState {
    pub config: Config,
    pub shutdown: CancellationToken,
    pub listen_states: ListenStates,
    pub name_check: NameCheck,
    pub titles: Titles,
    pub initiatives: InitiativeReadings,
    pub plan_answers: PlanAnswers,
    /// Shared by all that reads from GitHub.
    pub github_turns: Arc<ReadTurns>,
    /// The `agent-board` that starts sessions; `None` when this server was not told where it
    /// is, and then it cannot start them.
    pub launcher: Option<PathBuf>,
    pub start_timings: StartTimings,
    pub session_host_timings: SessionHostTimings,
    /// Taken by each start for its whole run, its event record included, so that one runs at a
    /// time; never the board-write lock.
    pub starts: tokio::sync::Mutex<()>,
    /// The relays of the pages' terminals, each counted from its upgrade request until it has
    /// closed its page.
    pub page_relays: TaskTracker,
    pub prompt_turns: PromptTurns,
    pub finishing_connections: FinishingConnections,
    pub size_arbiters: SizeArbiters,
    pub typed_deliveries: SessionRuns,
    /// The messages of the message boxes. Changed only under the board-write lock.
    pub messages: SessionMessages,
    /// The runs that tell the session hosts the session tags.
    pub tag_senders: SessionRuns,
    /// The starts that succeeded, from which the starting sessions are worked out.
    pub starting: StartingSessions,
    /// Told whenever there is a new pull request to read: an automatic PR item was made or a
    /// session began to wait. It keeps the news for one who is not waiting yet.
    pub pull_refresh_wanted: Notify,
    /// Told whenever something changed that may answer what a session waits for.
    pub waits_to_judge: Notify,
    pub refused_names: RefusedNames,
    /// Shared, as its work blocks and so runs on other threads; it has a lock of its own.
    pub images: Arc<ImagesDirectory>,
    /// The push notifications, or why there are none.
    pub push: Result<Arc<PushEngine>, PushUnavailable>,
    /// What stays stored while there are no push notifications.
    pub kept_subscriptions: KeptSubscriptions,
    pub usage: KeptUsage,
    pub machine: KeptMachine,
    pub session_keys: SessionKeys,
    pub callers: CallersRecord,
    /// Shared, as writing its list blocks and so runs on other threads; it has locks of its own.
    pub paired_devices: Arc<PairedDevices>,
    pub deploy_follow: DeployFollowing,
    clock: WallClock,
    events: EventLog,
    boards: Mutex<Boards>,
    endings: Endings,
    /// Shared, as each start under way holds it to end its own state.
    resumed_starts: Arc<ResumedStarts>,
    /// Shared, as the start under way holds it to end its own state.
    hub_start: Arc<HubStart>,
    directory_checks: DirectoryChecks,
    /// Shared, as each refresh holds it to keep its answer.
    program_checks: Arc<ProgramChecks>,
    moves: Moves,
    activities: Activities,
    task_activities: TaskActivities,
    /// Behind a lock of its own only so that the reader of a built application can be replaced.
    task_changes: RwLock<TaskChanges>,
    page_connections: AtomicU64,
}

/// What only the holder of the board-write lock may touch.
struct Boards {
    store: Store,
    queue: KeptQueue,
    lines: KeptLines,
    unreadable: UnreadableLog,
}

impl AppState {
    /// The state of a server that cannot start sessions until it is given a launcher.
    pub fn new(config: Config, shutdown: CancellationToken, name_check: NameCheckSettings) -> Self {
        let store = Store::new(&config.state_dir);
        Self {
            events: EventLog::new(&config.state_dir),
            task_activities: TaskActivities::open(
                config.push.private_directory.as_deref(),
                config.task_activity,
                &store,
            ),
            boards: Mutex::new(Boards {
                queue: KeptQueue::open(
                    config.push.private_directory.as_deref(),
                    &store,
                    Timestamp::now(),
                ),
                lines: KeptLines::open(config.push.private_directory.as_deref()),
                store,
                unreadable: UnreadableLog::default(),
            }),
            task_changes: RwLock::new(TaskChanges::new(
                open_repository_reads(&config, ReadSettings::default()),
                config.changes_deny.clone(),
            )),
            endings: Endings::default(),
            resumed_starts: Arc::default(),
            hub_start: Arc::default(),
            directory_checks: DirectoryChecks::default(),
            program_checks: Arc::default(),
            moves: Moves::default(),
            activities: Activities::default(),
            listen_states: ListenStates::new(config.listen.extra()),
            name_check: NameCheck::new(name_check),
            titles: Titles::default(),
            initiatives: InitiativeReadings::default(),
            plan_answers: PlanAnswers::default(),
            github_turns: Arc::default(),
            page_connections: AtomicU64::new(0),
            launcher: None,
            start_timings: StartTimings::default(),
            session_host_timings: SessionHostTimings::default(),
            starts: tokio::sync::Mutex::new(()),
            page_relays: TaskTracker::new(),
            prompt_turns: PromptTurns::default(),
            finishing_connections: FinishingConnections::default(),
            size_arbiters: SizeArbiters::default(),
            typed_deliveries: SessionRuns::default(),
            messages: SessionMessages::default(),
            tag_senders: SessionRuns::default(),
            starting: StartingSessions::default(),
            pull_refresh_wanted: Notify::new(),
            waits_to_judge: Notify::new(),
            refused_names: RefusedNames::default(),
            images: Arc::new(ImagesDirectory::new(&config.state_dir)),
            push: Err(PushUnavailable::Off(PushOff::NotOn)),
            kept_subscriptions: KeptSubscriptions::new(&config.push),
            usage: KeptUsage::default(),
            machine: KeptMachine::default(),
            session_keys: SessionKeys::default(),
            callers: CallersRecord::default(),
            paired_devices: Arc::new(PairedDevices::nowhere(shutdown.clone())),
            deploy_follow: DeployFollowing::open(&config),
            clock: WallClock::default(),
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

    /// Waits for the session hosts it ends or types into as `timings` say.
    #[must_use]
    pub const fn waiting_for_session_hosts(mut self, timings: SessionHostTimings) -> Self {
        self.session_host_timings = timings;
        self
    }

    /// Opens the push notifications with `parts`, if the configuration has them on.
    #[must_use]
    pub fn pushing_with(mut self, parts: PushParts) -> Self {
        self.push = PushEngine::open(&self.config, parts);
        self
    }

    /// Reads the paired devices from the private directory, if the configuration has one, and goes
    /// by `clock` for them.
    #[must_use]
    pub fn pairing_by(mut self, clock: Clock) -> Self {
        self.paired_devices = Arc::new(PairedDevices::open(
            self.config.push.private_directory.as_deref(),
            clock,
            self.shutdown.clone(),
        ));
        self
    }

    /// Goes by `clock` for the requests and the deploy queue.
    #[must_use]
    pub fn going_by(mut self, clock: WallClock) -> Self {
        self.clock = clock;
        self
    }

    pub fn now(&self) -> Timestamp {
        (self.clock.0)()
    }

    /// Reads the repositories behind the changes of a task as `settings` say, apart from their
    /// private directory. It blocks.
    pub fn read_repositories_with(&self, settings: ReadSettings) {
        let changes = TaskChanges::new(
            open_repository_reads(&self.config, settings),
            self.config.changes_deny.clone(),
        );
        *self
            .task_changes
            .write()
            .unwrap_or_else(PoisonError::into_inner) = changes;
    }

    pub fn task_changes(&self) -> TaskChanges {
        self.task_changes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub const fn events(&self) -> &EventLog {
        &self.events
    }

    pub(crate) const fn endings(&self) -> &Endings {
        &self.endings
    }

    pub(crate) const fn resumed_starts(&self) -> &Arc<ResumedStarts> {
        &self.resumed_starts
    }

    pub(crate) const fn hub_start(&self) -> &Arc<HubStart> {
        &self.hub_start
    }

    pub(crate) const fn directory_checks(&self) -> &DirectoryChecks {
        &self.directory_checks
    }

    pub(crate) const fn program_checks(&self) -> &Arc<ProgramChecks> {
        &self.program_checks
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
            at: self.now(),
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

/// Opens the reader in the server's private directory, removing what an earlier server left there.
fn open_repository_reads(config: &Config, settings: ReadSettings) -> RepositoryReads {
    RepositoryReads::open(ReadSettings {
        private_directory: config.push.private_directory.clone(),
        ..settings
    })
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

    pub(crate) fn task_activities(&self) -> &TaskActivities {
        &self.app.task_activities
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

    /// Logs why a board that was read could not be checked for input to type, as
    /// `report_unreadable` does.
    pub fn report_uncheckable(&mut self, sid: &str, error: &dyn std::error::Error) {
        let reason = error.to_string();
        let details = chain(error);
        self.boards
            .unreadable
            .report(sid, Use::Deliver, &reason, || {
                format!("cannot check the board of session {sid} for input to type:\n{details}")
            });
    }

    /// Notes that the board of the session can be checked again, so a later failure is logged
    /// anew.
    pub fn forget_uncheckable(&mut self, sid: &str) {
        self.boards.unreadable.clear(sid, Use::Deliver);
    }

    /// Writes the board of a session.
    pub fn save(&self, sid: &str, board: &Board) -> Result<(), StoreError> {
        self.boards.store.save(sid, board)
    }

    /// Deletes the board of a session with its lifeline and what its events told.
    pub fn delete(&self, sid: &str) -> Result<(), StoreError> {
        self.boards.store.delete_board(sid)?;
        self.session_deleted(sid);
        Ok(())
    }

    /// Forgets what the events of a session told, whose board has been deleted, and its messages,
    /// and removes what is stored of it.
    pub fn session_deleted(&self, sid: &str) {
        self.app.activities.forget(sid);
        self.app.task_activities.remove(sid);
        self.app.resumed_starts.forget_failure(sid);
        self.app.messages.forget(sid);
    }

    /// Fails the messages that still wait to be typed into a session whose program ended, so that
    /// none is typed into a later one.
    pub fn fail_unsent_messages(&self, sid: &str) {
        let failed = self
            .app
            .messages
            .fail_unsent(sid, &Refusal::Ended.to_string());
        self.record(failed);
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

    /// The session as the API shows it.
    pub fn view(&self, sid: &str, board: &Board) -> Result<Fields, Error> {
        let live = self.boards.store.is_live(sid)?;
        let ending = self.app.endings.shown(sid, live, Instant::now());
        let mut view = board.view(sid, live, epoch_seconds(self.at))?;
        self.show_deployments(sid, &mut view)?;
        if let Some(ending) = ending {
            view.insert("ending".to_owned(), ending);
        }
        if let Some(derived_state) = view.get_mut(DERIVED_STATE) {
            remove_open_dialogs(derived_state);
        }
        // All derived here alone: a value stored in a board file is never shown.
        for member in [RESUMING, RESUME_FAILED] {
            view.shift_remove(member);
        }
        if let Some(shown) = self.app.resumed_starts.shown(sid, live) {
            let (member, value) = shown.member();
            view.insert(member.to_owned(), value);
        }
        match self.displayed_title(sid) {
            Some(title) => view.insert("displayedTitle".to_owned(), Value::String(title)),
            None => view.remove("displayedTitle"),
        };
        match self.app.activities.now(sid) {
            Some(now) => view.insert("derivedNow".to_owned(), serde_json::to_value(now)?),
            None => view.remove("derivedNow"),
        };
        match self.shown_pause(sid, board, live) {
            Some(pause) => view.insert("pause".to_owned(), serde_json::to_value(pause)?),
            None => view.shift_remove("pause"),
        };
        if live && self.can_read_images(board) {
            view.insert("images".to_owned(), Value::Bool(true));
        } else {
            view.remove("images");
        }
        if live {
            let takes_messages = board.link().is_some_and(|link| link.takes_deliveries);
            view.insert("takesMessages".to_owned(), Value::Bool(takes_messages));
        } else {
            view.shift_remove("takesMessages");
        }
        let messages = self.app.messages.shown(sid, self.at);
        if messages.is_empty() {
            view.shift_remove("messages");
        } else {
            view.insert("messages".to_owned(), serde_json::to_value(messages)?);
        }
        let window_notice = board
            .link()
            .filter(|_| live)
            .and_then(|link| self.app.starting.window_notice(&link));
        match window_notice {
            Some(notice) => view.insert("windowNotice".to_owned(), Value::String(notice)),
            None => view.remove("windowNotice"),
        };
        let plan = board
            .initiative_dir()
            .and_then(|directory| self.app.initiatives.plan(directory));
        let session = board.session();
        let items = view.get("items").and_then(Value::as_array);
        let items = items.into_iter().flatten().filter_map(Value::as_object);
        let to_draw = views::to_draw(&session, items.map(Item::new), plan.is_some());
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
        match plan {
            Some(plan) => {
                let summary = self
                    .plan_facts(sid, board, &plan, live)
                    .tell(&plan)
                    .summary();
                view.insert("initiative".to_owned(), serde_json::to_value(summary)?)
            }
            None => view.shift_remove("initiative"),
        };
        Ok(view)
    }

    /// Whether a question waits in the session's terminal, which typed text would answer.
    pub fn has_open_question(&self, sid: &str, board: &Board) -> bool {
        self.read_activity(sid, board, SessionActivity::has_open_question)
    }

    /// Whether what is open in the session's terminal keeps the message of its pause from being
    /// typed.
    pub fn is_pause_message_held(&self, sid: &str, board: &Board) -> bool {
        self.read_activity(sid, board, |activity| pause::is_held(board, activity))
    }

    /// Whether the session is paused or about to be, or its resume message is still to be typed.
    pub fn is_paused(&self, sid: &str, board: &Board) -> bool {
        pause::is_message_due(board)
            || self
                .read_activity(sid, board, |activity| {
                    pause::shown(board, activity, true, self.at)
                })
                .is_some_and(|shown| shown.state != pause::State::Resuming)
    }

    /// What `ask` reads from the activity of the session.
    fn read_activity<T>(
        &self,
        sid: &str,
        board: &Board,
        ask: impl FnOnce(&SessionActivity) -> T,
    ) -> T {
        let session = board.session();
        self.app
            .activities
            .read(sid, session.get(DERIVED_STATE), ask)
    }

    /// The pause of the session as the API shows it, `None` without one.
    pub fn shown_pause(&self, sid: &str, board: &Board, live: bool) -> Option<ShownPause> {
        let facts = self.read_activity(sid, board, |activity| {
            pause::shown(board, activity, live, self.at)
        })?;
        let resumed_start = self.app.resumed_starts.shown(sid, live);
        Some(ShownPause::new(
            facts,
            resumed_start.as_ref().map(|shown| &shown.start),
        ))
    }

    /// What the plan of the session's initiative is told with. `live` says whether the session
    /// runs right now.
    pub fn plan_facts(&self, sid: &str, board: &Board, plan: &Plan, live: bool) -> PlanFacts {
        let activities = &self.app.task_activities;
        PlanFacts::gather(
            board,
            live,
            &self.app.plan_answers,
            activities.summary(sid, &plan.activity_plan()),
            activities.is_off(),
            self.at,
        )
    }

    /// The lines of a task of the plan, the latest ones or those before `cursor`, and whether the
    /// setting has the files and commands of the calls dropped.
    pub fn task_timeline(
        &self,
        sid: &str,
        plan: &Plan,
        task: &TaskId,
        cursor: Option<Cursor>,
    ) -> (Timeline, bool) {
        let activities = &self.app.task_activities;
        let timeline = activities.timeline(sid, &plan.activity_plan(), task, cursor);
        (timeline, activities.is_off())
    }

    /// Whether the session is controllable and runs where the images directory can be read.
    fn can_read_images(&self, board: &Board) -> bool {
        board
            .link()
            .and_then(|link| link.location.parse().ok())
            .is_some_and(|location| images::readable_from(&self.app.config, location))
    }

    /// The title the board shows for the session.
    pub fn displayed_title(&self, sid: &str) -> Option<String> {
        let titles = self.app.titles.get(sid);
        displayed_title(titles.custom.as_deref(), titles.automatic.as_deref()).map(str::to_owned)
    }

    /// The item as the API shows it, if the board has it.
    pub fn item_view(&self, board: &Board, item_id: &str) -> Result<Option<Fields>, Error> {
        let mut item = board.item_view(item_id, epoch_seconds(self.at))?;
        if let Some(item) = &mut item {
            self.show_deploy(item)?;
        }
        Ok(item)
    }

    /// The deployment that the API shows as this item of the session, if it is one.
    pub fn deployment_item(&self, sid: &str, item_id: &str) -> Option<Fields> {
        let queue = self.deploy_queue();
        if queue.last_hub() != Some(sid) {
            return None;
        }
        queue.item(item_id, self.at).ok()
    }

    /// Tells on the items of a session how the deployments of its pull requests stand, and adds the
    /// whole deploy queue to those of the hub.
    fn show_deployments(&self, sid: &str, view: &mut Fields) -> Result<(), Error> {
        let Some(items) = view.get_mut("items").and_then(Value::as_array_mut) else {
            return Ok(());
        };
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            self.show_deploy(item)?;
        }
        let queue = self.deploy_queue();
        if queue.last_hub() == Some(sid) {
            items.extend(queue.items(self.at).into_iter().map(Value::Object));
        }
        Ok(())
    }

    /// Tells on the item of a pull request how its deployment stands. It is derived here alone, so
    /// one that is stored is taken off.
    fn show_deploy(&self, item: &mut Fields) -> Result<(), Error> {
        const DEPLOY: &str = "deploy";

        item.shift_remove(DEPLOY);
        let view = Item::new(&*item);
        let Some(pull) = view.pull_request() else {
            return Ok(());
        };
        let owners = &self.app.config.deploy_owners;
        let is_open = view.is_open();
        if let Some(deploy) = self.deploy_queue().pull_deploy(&pull, is_open, owners) {
            item.insert(DEPLOY.to_owned(), serde_json::to_value(deploy)?);
        }
        Ok(())
    }

    pub fn deploy_queue(&self) -> &DeployQueue {
        self.boards.queue.get()
    }

    /// Reads the queue, the readings and the lines about them as one.
    pub fn with_deployments<T>(&self, read: impl FnOnce(Deployments<'_>) -> T) -> T {
        read(Deployments {
            queue: self.deploy_queue(),
            readings: &self.app.deploy_follow.readings(),
            lines: self.boards.lines.get(),
        })
    }

    /// Changes the deploy queue as someone asked for, as [`Self::change_deployments`] does.
    pub fn change_queue<T>(
        &mut self,
        change: impl FnOnce(&mut DeployQueue) -> Result<Applied<T>, QueueRefusal>,
    ) -> Result<T, Error> {
        self.change_deployments(|queue, _, _| change(queue))
    }

    /// Changes the deploy queue and the lines about it as someone asked for, and records the events
    /// once they are written. Nothing changes when it is refused or cannot be written.
    pub fn change_deployments<T>(
        &mut self,
        change: impl FnOnce(
            &mut DeployQueue,
            &mut DeployLines,
            &DeployReadings,
        ) -> Result<Applied<T>, QueueRefusal>,
    ) -> Result<T, Error> {
        self.boards.queue.check()?;
        let readings = self.app.deploy_follow.readings();
        let mut queue = self.deploy_queue().clone();
        let mut lines = self.boards.lines.get().clone();
        let applied = change(&mut queue, &mut lines, &readings)?;
        self.keep_deployments(queue, lines, &readings)?;
        if applied.changed {
            self.record(applied.events);
        }
        Ok(applied.value)
    }

    /// Lets the deploy queue follow what happened to a session, as [`Self::update_deployments`]
    /// does.
    pub fn update_queue(&mut self, change: impl FnOnce(&mut DeployQueue) -> Applied) {
        self.update_deployments(|queue, _, _| change(queue));
    }

    /// Lets the deploy queue and the lines about it follow what happened. Nobody asked for that, so
    /// what cannot be written stays as it is and is logged. Answers whether anything was changed.
    pub fn update_deployments(
        &mut self,
        change: impl FnOnce(&mut DeployQueue, &mut DeployLines, &DeployReadings) -> Applied,
    ) -> bool {
        let readings = self.app.deploy_follow.readings();
        let mut queue = self.deploy_queue().clone();
        let mut lines = self.boards.lines.get().clone();
        let applied = change(&mut queue, &mut lines, &readings);
        match self.keep_deployments(queue, lines, &readings) {
            Ok(is_changed) => {
                if applied.changed {
                    self.record(applied.events);
                }
                is_changed
            }
            Err(error) => {
                tracing::error!("cannot update the deployments:\n{}", chain(&error));
                false
            }
        }
    }

    /// Writes what a change made of the queue and the lines, after the lines have caught up with
    /// it. Every change goes through here, so the lines never stay behind. Answers whether anything
    /// was written; lines that cannot be are only logged once the queue is.
    fn keep_deployments(
        &mut self,
        queue: DeployQueue,
        mut lines: DeployLines,
        readings: &DeployReadings,
    ) -> Result<bool, Error> {
        // A queue that cannot be used reads as empty, which says nothing about the lines.
        if self.boards.queue.check().is_ok() {
            lines.update(&queue, readings, self.at);
        }
        let is_queue_changed = queue != *self.deploy_queue();
        if is_queue_changed {
            self.boards.queue.put(queue)?;
            self.app.deploy_follow.wake();
            self.app.waits_to_judge.notify_one();
        }
        let are_lines_changed = lines != *self.boards.lines.get();
        if are_lines_changed && let Err(error) = self.boards.lines.put(lines) {
            if !is_queue_changed {
                return Err(error.into());
            }
            tracing::error!("cannot keep the deployment lines:\n{}", chain(&error));
        }
        Ok(is_queue_changed || are_lines_changed)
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
    /// To check it for input to type.
    Deliver,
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

    use board_core::config::{PushSettings, StartSettings, TaskActivitySetting, UsageSettings};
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
            listen: ListenAddresses::default(),
            control_sockets: None,
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(state.path().join("private"))),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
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
        let board = board_with(&json!({
            "archived": false, "title": "Own", "goal": "Aim", "state": "done", "now": "Then",
        }));
        app.lock().store().save("sid", &board).unwrap();

        let view = app.lock().view("sid", &board).unwrap();
        for unread in ["title", "goal", "state", "now", "displayedTitle"] {
            assert!(!view.contains_key(unread), "{unread}");
        }

        let mut titles = TranscriptTitles {
            custom: None,
            automatic: Some("Automatic".to_owned()),
        };
        for expected in ["Automatic", "Renamed"] {
            app.titles
                .replace(HashMap::from([("sid".to_owned(), titles.clone())]));
            let view = app.lock().view("sid", &board).unwrap();
            assert_eq!(view["displayedTitle"], json!(expected));
            titles.custom = Some("Renamed".to_owned());
        }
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

    #[test]
    fn a_session_shows_what_its_pause_means_and_its_silence_as_it_is_stored() {
        let state = tempfile::tempdir().unwrap();
        let app = app(&state);
        let silenced = json!({"since": "2025-12-15T07:00:01.000Z"});
        let board = board_with(&json!({
            "archived": false,
            "pause": {
                "askedAt": "2025-12-15T07:00:02.000Z",
                "forced": true,
                "everTyped": true,
                "workedAgain": true,
                "message": {
                    "state": "confirmed",
                    "sentAt": "2025-12-15T07:00:03.000Z",
                    "mark": "[[board:sid-1]]",
                },
                "pausedAt": "2025-12-15T07:00:05.000Z",
                "backgroundCount": 2,
            },
            "silenced": silenced,
        }));
        app.lock().store().save("sid", &board).unwrap();

        let view = app.lock().view("sid", &board).unwrap();

        assert_eq!(
            view["pause"],
            json!({
                "state": "paused",
                "forced": true,
                "askedAt": "2025-12-15T07:00:02.000Z",
                "pausedAt": "2025-12-15T07:00:05.000Z",
                "notRunning": true,
                "words": "Paused, its Claude Code is not running",
            })
        );
        assert_eq!(view["silenced"], silenced);
    }

    #[test]
    fn a_session_without_a_pause_that_can_be_read_shows_none() {
        let state = tempfile::tempdir().unwrap();
        let app = app(&state);
        for session in [
            json!({"archived": false}),
            json!({"archived": false, "pause": {"state": "paused"}}),
        ] {
            let board = board_with(&session);
            app.lock().store().save("sid", &board).unwrap();

            let view = app.lock().view("sid", &board).unwrap();
            assert!(!view.contains_key("pause"), "{session}");
            assert!(!view.contains_key("silenced"), "{session}");
        }
    }
}
