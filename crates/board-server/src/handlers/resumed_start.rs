//! Starting an ended session again from the page, with its conversation, and which sessions a page
//! may offer that for.

use std::collections::HashSet;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use board_core::board::{Board, Fields, Link};
use board_core::config::StartSettings;
use board_core::store::LoadError;
use board_core::transcript;
use board_session_host::error_file;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use serde_json::{Map, Value, json};

use crate::error::{Error, chain};
use crate::handlers::registration::is_same_program;
use crate::handlers::{pause, start};
use crate::resumed_starts::{
    Attempt, KnownProgram, NotResumable, RegisteredStart, ResumedStartId, ResumedStarts,
    can_be_a_conversation, offered_locations,
};
use crate::routes::Id;
use crate::session_hosts;
use crate::start::command::{Given, StartLocation};
use crate::start::{ResumedStartRequest, StartFailure, StartRequest, Started};
use crate::starting::HostIdentity;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Why a start failed whose session host left no report.
const ENDED_EARLY: &str = "it ended before it registered";
/// Why a start failed whose session host cannot be asked for.
const NOT_REGISTERED: &str = "it did not register";
/// How many characters of a program's line are quoted.
const QUOTED_LIMIT: usize = 200;

/// When a resumed start learned that it failed.
#[derive(Debug, Clone, Copy)]
enum Learned {
    WhileStarting,
    ByWatch,
}

/// Why a resumed start failed, as its session shows it. A program that ended is quoted with the
/// last line it printed, for the page alone: what a program printed goes into no log.
fn reason(failure: &StartFailure, learned: Learned) -> String {
    let StartFailure::Ended { exit_code, output } = failure else {
        return failure.to_string();
    };
    let ended = match learned {
        Learned::WhileStarting => failure.to_string(),
        Learned::ByWatch => format!("{ENDED_EARLY}, with exit status {exit_code}"),
    };
    match last_line(output) {
        Some(line) => format!("{ended}; its last line was \"{line}\""),
        None => ended,
    }
}

/// The last line of `output` that is not blank, cut to [`QUOTED_LIMIT`].
fn last_line(output: &str) -> Option<String> {
    let line = output
        .lines()
        .rev()
        .map(printable)
        .find(|line| !line.is_empty())?;
    Some(match line.char_indices().nth(QUOTED_LIMIT) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    })
}

/// `line` without control characters, where a tab is a space, and trimmed.
fn printable(line: &str) -> String {
    let printed: String = line
        .chars()
        .map(|character| if character == '\t' { ' ' } else { character })
        .filter(|character| !character.is_control())
        .collect();
    printed.trim().to_owned()
}

/// Where a session ran, by the board's record of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    location: SessionLocation,
    link: Link,
}

impl Record {
    /// `None` when the board has no link, or one of a location this server does not know.
    fn of(board: &Board) -> Option<Self> {
        let link = board.link()?;
        let location = link.location.parse().ok()?;
        Some(Self { location, link })
    }
}

/// Starts the session again where the board has it on record, and answers as a start does. The
/// session is under way until it has registered or its session host is gone, which is watched
/// after the answer.
pub(crate) async fn start(
    app: Arc<AppState>,
    sid: Id,
    body: Fields,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    let request = ResumedStartRequest::from_request(body)?;
    // In a task of its own, as a client that leaves drops this future.
    let started = tokio::spawn(check_and_run(Arc::clone(&app), sid, request, remote)).await??;
    Ok(start::reply(&app, &started).await)
}

async fn check_and_run(
    app: Arc<AppState>,
    sid: Id,
    request: ResumedStartRequest,
    remote: Option<IpAddr>,
) -> Result<Started, Error> {
    let resumed_start = ResumedStartId::random().map_err(Error::ResumedStartId)?;
    let entered = enter(&app, &sid, &request, &resumed_start).await?;
    let attempt = entered.attempt;
    let request = StartRequest {
        directory: entered.record.link.cwd,
        location: entered.location,
        given: Given::Conversation {
            sid: sid.as_str().to_owned(),
            resumed_start,
        },
        window: request.window,
    };
    match start::run_and_record(Arc::clone(&app), request, remote, attempt.naming()).await {
        Ok(started) => {
            let watch = Watch {
                app,
                attempt,
                started: started.clone(),
            };
            tokio::spawn(watch.run());
            Ok(started)
        }
        Err(error) => {
            if let Error::Start(failure) = &error {
                attempt.fail(reason(failure, Learned::WhileStarting));
            }
            Err(error)
        }
    }
}

/// A resumed start that passed every check and is entered as under way.
struct Entered {
    attempt: Attempt,
    record: Record,
    location: StartLocation,
}

/// Checks that the session can be started again and enters `resumed_start` as under way.
///
/// The session hosts are asked and the files looked at without the board-write lock, so what the
/// board says is checked again under it; a session that ran somewhere else in the meantime is
/// looked at anew.
async fn enter(
    app: &Arc<AppState>,
    sid: &Id,
    request: &ResumedStartRequest,
    resumed_start: &ResumedStartId,
) -> Result<Entered, Error> {
    loop {
        let checked = sid.clone();
        let known = app
            .with_lock(move |locked| known_of_ended(locked, &checked))
            .await?;
        if runs_any(app, &known.programs).await {
            return Err(NotResumable::Running.into());
        }
        let record = known.record.clone().ok_or(NotResumable::NoRecord)?;
        let location = request.location(record.location)?;
        let offered = offered_locations(
            record.location,
            Path::new(&record.link.cwd),
            &app.config.start,
        );
        if !offered.contains(&location.session_location()) {
            return Err(NotResumable::OtherLocation.into());
        }
        let (looking, checked, directory) = (Arc::clone(app), sid.clone(), record.link.cwd.clone());
        tokio::task::spawn_blocking(move || look_at_files(&looking, checked.as_str(), &directory))
            .await??;
        let (checked, resumed_start) = (sid.clone(), resumed_start.clone());
        let attempt = app
            .with_lock(move |locked| {
                if known_of_ended(locked, &checked)? != known {
                    return Ok(None);
                }
                locked
                    .app()
                    .resumed_starts()
                    .begin(checked.as_str(), resumed_start)
                    .map(Some)
                    .ok_or_else(|| NotResumable::Resuming.into())
            })
            .await?;
        if let Some(attempt) = attempt {
            return Ok(Entered {
                attempt,
                record,
                location,
            });
        }
    }
}

/// What the board knows of a session that is not live and is not being started again.
#[derive(Debug, PartialEq, Eq)]
struct KnownOfEnded {
    record: Option<Record>,
    /// Those that may run without a lifeline.
    programs: Vec<KnownProgram>,
}

impl KnownOfEnded {
    fn of(board: &Board, sid: &str, resumed_starts: &ResumedStarts) -> Self {
        Self {
            record: Record::of(board),
            programs: resumed_starts.known_programs(sid, board.link().as_ref()),
        }
    }
}

fn known_of_ended(locked: &mut Locked<'_>, sid: &Id) -> Result<KnownOfEnded, Error> {
    let board = locked.load(sid)?;
    if locked.store().is_live(sid.as_str())? {
        return Err(NotResumable::Running.into());
    }
    let resumed_starts = locked.app().resumed_starts();
    if resumed_starts.is_under_way(sid.as_str()) {
        return Err(NotResumable::Resuming.into());
    }
    Ok(KnownOfEnded::of(&board, sid.as_str(), resumed_starts))
}

/// Whether one of `programs` runs right now. It asks their session hosts, so not under the
/// board-write lock.
async fn runs_any(app: &AppState, programs: &[KnownProgram]) -> bool {
    let Some(sockets) = app.config.control_sockets.clone().map(SocketDirectory::new) else {
        return false;
    };
    for program in programs {
        if session_hosts::runs(&sockets, program).await {
            return true;
        }
    }
    false
}

/// Looks on the disk for the directory and the conversation, as what the title reader holds stays
/// when a file goes away.
fn look_at_files(app: &AppState, sid: &str, directory: &str) -> Result<(), Error> {
    if !Path::new(directory).is_dir() {
        return Err(NotResumable::DirectoryGone.into());
    }
    if !can_be_a_conversation(sid) {
        return Err(NotResumable::NoConversation.into());
    }
    let projects = &app.config.projects_dir;
    let project_dirs = transcript::project_dirs(projects).map_err(|error| {
        tracing::warn!("cannot list {}: {error}", projects.display());
        NotResumable::NoConversation
    })?;
    transcript::find(&project_dirs, sid)
        .map(drop)
        .ok_or_else(|| NotResumable::NoConversation.into())
}

/// The watch over a start that worked, until its session has registered, which ends the attempt, or
/// is gone.
struct Watch {
    app: Arc<AppState>,
    attempt: Attempt,
    started: Started,
}

impl Watch {
    async fn run(self) {
        let waits = self.app.start_timings.registration;
        let gives_up_at = tokio::time::Instant::now() + waits.unwatched;
        loop {
            tokio::select! {
                () = self.app.shutdown.cancelled() => return,
                () = tokio::time::sleep(waits.ask_every) => {}
            }
            if !self.attempt.is_under_way() {
                return;
            }
            match self.started.identity {
                Some(identity) if self.is_gone(identity).await => {
                    let reason = self.reported().await;
                    return self
                        .attempt
                        .fail(reason.unwrap_or_else(|| ENDED_EARLY.to_owned()));
                }
                None if tokio::time::Instant::now() >= gives_up_at => {
                    return self.attempt.fail(NOT_REGISTERED.to_owned());
                }
                _ => {}
            }
        }
    }

    /// Whether the session host has ended. One that does not answer in time has not.
    async fn is_gone(&self, identity: HostIdentity) -> bool {
        let (starting, name) = (&self.app.starting, &self.started.name);
        if let Some(path) = self.app.config.control_sockets.clone() {
            // Asking forgets the start of a session host that is gone.
            starting.ask_one(&SocketDirectory::new(path), name).await;
        }
        !starting.remembers(name, identity)
    }

    /// What the session host left to say of its end. A later start under the same name has the
    /// report to itself.
    async fn reported(&self) -> Option<String> {
        let sockets = SocketDirectory::new(self.app.config.control_sockets.clone()?);
        let name = self.started.name.clone();
        let _start = self.app.starts.lock().await;
        if self.app.starting.is_remembered(&name) {
            return None;
        }
        let taken = tokio::task::spawn_blocking(move || {
            error_file::take(&sockets, &name)
                .inspect_err(|error| tracing::warn!("cannot read the report of {name}: {error}"))
        })
        .await;
        let report = taken.ok()?.ok()??;
        Some(reason(&StartFailure::from(report), Learned::ByWatch))
    }
}

/// Holds the start of a session that has registered until the session is live, its program has
/// ended, or its board is gone or linked to another program, in the background. However long the
/// program runs without a lifeline, the start is held; only where no session host can be asked is
/// it let go after a while, so that its pause is settled like that of any other session.
///
/// A session that is live is given its resume message: the event of its start may have come before
/// that, and no other may follow while the program waits for the user.
pub(super) fn watch_registered(app: &Arc<AppState>, start: RegisteredStart, link: Link) {
    let app = Arc::clone(app);
    tokio::spawn(async move {
        let waits = app.start_timings.registration;
        let gives_up_at = tokio::time::Instant::now() + waits.unwatched;
        let sockets = app.config.control_sockets.clone().map(SocketDirectory::new);
        let Some(sid) = Id::parse(start.sid()) else {
            return;
        };
        while sockets.is_some() || tokio::time::Instant::now() < gives_up_at {
            tokio::select! {
                () = app.shutdown.cancelled() => return,
                () = tokio::time::sleep(waits.ask_every) => {}
            }
            let (looked_at, expected) = (sid.clone(), link.clone());
            match app
                .with_lock(move |locked| standing(locked, &looked_at, &expected))
                .await
            {
                Ok(Standing::Live) => return typed_delivery::start(&app, &sid),
                Ok(Standing::Left) => return,
                Ok(Standing::Waiting) => {}
                Err(error) => tracing::warn!(
                    "cannot tell whether session {} is live:\n{}",
                    start.sid(),
                    chain(&error)
                ),
            }
            if let Some(sockets) = &sockets
                && session_hosts::has_ended(sockets, &link.name, link.program_pid).await
            {
                return;
            }
        }
    });
}

/// How a session stands that has registered through its resumed start.
#[derive(Debug, Clone, Copy)]
enum Standing {
    Live,
    /// Its board is gone or linked to another program, as after `/clear`.
    Left,
    Waiting,
}

/// How the session stands that registered with `link`. A board that cannot be read, which is
/// logged once, does not say that the program left it.
fn standing(locked: &mut Locked<'_>, sid: &Id, link: &Link) -> Result<Standing, Error> {
    if locked.store().is_live(sid.as_str())? {
        return Ok(Standing::Live);
    }
    let held = match locked.load(sid) {
        Ok(board) => board.link(),
        Err(LoadError::NoBoard { .. }) => None,
        Err(LoadError::Unreadable(_)) => return Ok(Standing::Waiting),
    };
    Ok(match held {
        Some(held) if is_same_program(&held, link) => Standing::Waiting,
        _ => Standing::Left,
    })
}

/// What a page may offer for one session, as far as its board tells.
struct Offer {
    sid: String,
    /// Why it cannot be paused.
    why: Option<&'static str>,
    /// How it can be started again; `None` for a live session.
    ended: Option<Ended>,
}

struct Ended {
    known: KnownOfEnded,
    is_resuming: bool,
}

/// Which sessions a page may offer to pause or to start again, and why it may not for the others.
///
/// The page asks for this often, so the conversations are those the title reader has found, and the
/// directories are looked at once in a while. Right after the server started the title reader has
/// read nothing, and every ended session is said to have no conversation until it has. The answer
/// waits for no session host either: it goes by what they last answered.
pub(crate) async fn session_controls(app: Arc<AppState>) -> Result<Value, Error> {
    let offers = app.with_lock(offers).await?;
    Ok(tokio::task::spawn_blocking(move || {
        let directories: HashSet<String> = offers
            .iter()
            .filter_map(|offer| offer.ended.as_ref()?.known.record.as_ref())
            .map(|record| record.link.cwd.clone())
            .collect();
        let there = app.directory_checks().there(directories, Instant::now());
        let programs = offers
            .iter()
            .filter_map(|offer| offer.ended.as_ref())
            .filter(|ended| !ended.is_resuming)
            .flat_map(|ended| ended.known.programs.iter().cloned())
            .collect();
        let running = running_of(&app, programs);
        let sessions: Map<String, Value> = offers
            .into_iter()
            .map(|offer| {
                let mut controls = pause::controls(offer.why);
                if let Some(ended) = offer.ended {
                    let has_conversation = can_be_a_conversation(&offer.sid)
                        && app.titles.has_conversation(&offer.sid);
                    controls.extend(ended.controls(
                        &there,
                        &running,
                        has_conversation,
                        &app.config.start,
                    ));
                }
                (offer.sid, controls.into())
            })
            .collect();
        json!({ "sessions": sessions })
    })
    .await?)
}

/// Those of `programs` that run, by the last answer of their session hosts, which are asked anew
/// in the background when that is due. It lists the control sockets, so not under the board-write
/// lock.
fn running_of(app: &AppState, mut programs: HashSet<KnownProgram>) -> HashSet<KnownProgram> {
    let Some(sockets) = app.config.control_sockets.clone().map(SocketDirectory::new) else {
        return HashSet::new();
    };
    // Where the sockets cannot be listed, any of the programs may still run.
    if let Some(names) = session_hosts::with_socket(&sockets) {
        let names: HashSet<SessionName> = names.into_iter().collect();
        programs.retain(|program| names.contains(program.name()));
    }
    let known = app.program_checks().known(programs, Instant::now());
    for refresh in known.due {
        let sockets = sockets.clone();
        tokio::spawn(async move { refresh.ask(&sockets).await });
    }
    known.running
}

fn offers(locked: &mut Locked<'_>) -> Result<Vec<Offer>, Error> {
    let mut offers = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let Ok(board) = board else { continue };
        let is_live = locked.store().is_live(&sid)?;
        let resumed_starts = locked.app().resumed_starts();
        offers.push(Offer {
            why: pause::why_not_pausable(&board, is_live),
            ended: (!is_live).then(|| Ended {
                known: KnownOfEnded::of(&board, &sid, resumed_starts),
                is_resuming: resumed_starts.is_under_way(&sid),
            }),
            sid,
        });
    }
    Ok(offers)
}

impl Ended {
    fn controls(
        self,
        there: &HashSet<String>,
        running: &HashSet<KnownProgram>,
        has_conversation: bool,
        settings: &StartSettings,
    ) -> Fields {
        let KnownOfEnded { record, programs } = self.known;
        let why = match &record {
            _ if self.is_resuming => Some(NotResumable::Resuming),
            _ if programs.iter().any(|program| running.contains(program)) => {
                Some(NotResumable::Running)
            }
            None => Some(NotResumable::NoRecord),
            Some(record) if !there.contains(&record.link.cwd) => Some(NotResumable::DirectoryGone),
            Some(_) if !has_conversation => Some(NotResumable::NoConversation),
            Some(_) => None,
        };
        let mut controls = Fields::new();
        controls.insert("resumable".to_owned(), why.is_none().into());
        if let Some(why) = why {
            controls.insert("whyNotResumable".to_owned(), why.kind().into());
        }
        let locations: Vec<Value> = record
            .iter()
            .flat_map(|record| {
                offered_locations(record.location, Path::new(&record.link.cwd), settings)
            })
            .map(|location| location.to_string().into())
            .collect();
        controls.insert("locations".to_owned(), locations.into());
        if let Some(record) = record {
            controls.insert("location".to_owned(), record.location.to_string().into());
            controls.insert("directory".to_owned(), record.link.cwd.into());
        }
        controls
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use board_session_host::error_file::ErrorReport;

    use super::*;
    use crate::start::{RegistrationWaits, StartTimings};
    use crate::starting_fixture::{Fixture, answer_listing};

    /// A session whose resumed start has registered and is watched.
    struct Watched(Fixture);

    impl Watched {
        const SID: &str = "sid";

        fn new(unwatched: Duration, adjust: impl FnOnce(&mut board_core::config::Config)) -> Self {
            let timings = StartTimings {
                registration: RegistrationWaits {
                    ask_every: Duration::from_millis(10),
                    unwatched,
                },
                ..StartTimings::default()
            };
            Self(Fixture::configured(timings, adjust))
        }

        fn app(&self) -> &Arc<AppState> {
            &self.0.app
        }

        fn watch(&self) {
            self.0.link_board_to_app(Self::SID);
            let starts = self.app().resumed_starts();
            let _attempt = starts
                .begin(Self::SID, ResumedStartId::random().unwrap())
                .unwrap();
            let start = starts.registered(Self::SID, Self::SID).unwrap();
            let board = self.app().lock().store().load(Self::SID).unwrap();
            watch_registered(self.app(), start, board.link().unwrap());
        }

        fn is_held(&self) -> bool {
            self.app().resumed_starts().has_registered(Self::SID)
        }

        /// Watches it while its program runs, and returns once that was asked for several times.
        async fn watch_while_its_program_runs(&self) {
            let listener = self.0.listen_as_app();
            let answered = Arc::<AtomicUsize>::default();
            let count = Arc::clone(&answered);
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    answer_listing(stream, SessionLocation::Cage).await;
                    count.fetch_add(1, Ordering::SeqCst);
                }
            });
            self.watch();
            until("asked for", || answered.load(Ordering::SeqCst) > 5).await;
            assert!(self.is_held());
        }
    }

    async fn until(what: &str, is_so: impl Fn() -> bool) {
        for _ in 0..1000 {
            if is_so() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("not {what}");
    }

    const LONG: Duration = Duration::from_secs(60);

    #[tokio::test]
    async fn a_registered_start_is_let_go_when_the_board_of_its_session_is_gone() {
        let watched = Watched::new(LONG, |_| {});
        watched.watch_while_its_program_runs().await;

        watched.app().lock().delete(Watched::SID).unwrap();

        until("let go", || !watched.is_held()).await;
    }

    #[tokio::test]
    async fn a_registered_start_is_let_go_when_the_server_shuts_down() {
        let watched = Watched::new(LONG, |_| {});
        watched.watch_while_its_program_runs().await;

        watched.app().shutdown.cancel();

        until("let go", || !watched.is_held()).await;
    }

    #[tokio::test]
    async fn a_registered_start_is_let_go_after_a_while_where_no_session_host_can_be_asked() {
        let unwatched = Duration::from_millis(200);
        let watched = Watched::new(unwatched, |config| config.control_sockets = None);
        let began = Instant::now();

        watched.watch();

        assert!(watched.is_held());
        until("let go", || !watched.is_held()).await;
        assert!(began.elapsed() >= unwatched, "{:?}", began.elapsed());
    }

    const AT_ONCE: &str = "the session ended at once with exit status";
    const LATER: &str = "it ended before it registered, with exit status";

    #[test]
    fn a_program_that_ended_is_said_with_its_exit_status_and_its_last_line() {
        let long = "ż".repeat(250);
        let just_fits = "ż".repeat(200);
        let cut = format!("{just_fits}…");
        let table: [(u8, &[u8], Option<&str>); 7] = [
            (
                1,
                b"the made-up program gave up\r\n",
                Some("the made-up program gave up"),
            ),
            (0, b"first\r\n  last  \r\n\r\n \t \r\n\r\n", Some("last")),
            (1, b"", None),
            (1, b"\r\n  \r\n\t\r\n", None),
            (1, long.as_bytes(), Some(&cut)),
            (1, just_fits.as_bytes(), Some(&just_fits)),
            (
                1,
                b"\x1b[31mred\x1b[0m\twords\x07\r\n\x1b[2K\x1b[0m\r\n",
                Some("red words"),
            ),
        ];
        let name = "work".parse().unwrap();

        for (exit_code, printed, line) in table {
            let failure = StartFailure::from(ErrorReport::ended(&name, exit_code, printed));
            let quoted = line.map_or_else(String::new, |line| {
                format!("; its last line was \"{line}\"")
            });

            for (learned, ended) in [(Learned::WhileStarting, AT_ONCE), (Learned::ByWatch, LATER)] {
                assert_eq!(
                    reason(&failure, learned),
                    format!("{ended} {exit_code}{quoted}"),
                    "{learned:?} {printed:?}"
                );
            }
        }
    }

    #[test]
    fn a_launcher_that_failed_is_said_in_its_own_words() {
        let name = "work".parse().unwrap();
        let failure = StartFailure::from(ErrorReport::failed(&name, "claude-cage is not on PATH"));

        for learned in [Learned::WhileStarting, Learned::ByWatch] {
            assert_eq!(
                reason(&failure, learned),
                "the launcher failed: claude-cage is not on PATH"
            );
        }
    }
}
