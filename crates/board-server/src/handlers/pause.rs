//! Pausing and resuming sessions, and what the pages may offer of it.
//!
//! A session host is asked before a press is recorded, without the board lock, so that a session
//! that does not answer is left as it was. The message itself is typed by a run of
//! [`typed_delivery`], which no request waits for.

use std::collections::HashMap;
use std::sync::Arc;

use axum::http::StatusCode;
use board_core::board::{Board, Fields};
use board_core::derived_state::Condition;
use board_core::events::PendingEvent;
use board_core::pause;
use board_core::paused_and_silenced::ShownPause;
use board_core::session_tag::SessionTag;
use board_core::store::StoreError;
use board_session_host::socket_dir::SocketDirectory;
use futures_util::future::join_all;
use serde_json::{Value, json};

use crate::controllable::{self, Refusal};
use crate::error::{Error, chain};
use crate::handlers::events::DERIVED_STATE;
use crate::routes::Id;
use crate::starting::Answering;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Where the requests come from, as the event log tells it.
pub(super) const FROM: &str = "a page";

const CANNOT_BE_PAUSED: Error = Error::Refused {
    kind: "cannot_be_paused",
    message: "cannot be paused from the board",
};
const NOT_PAUSED: Error = Error::Refused {
    kind: "not_paused",
    message: "the session has no pause",
};
const NOT_RUNNING: Error = Error::Refused {
    kind: "not_running",
    message: "This session is not running. Press Resume again to start it",
};

/// Pauses the session: `{"force": true|false}`.
pub(crate) async fn pause(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    let force = flag(body, "force")?;
    Press::Pause { force }.answer(app, sid).await
}

/// Resumes the session, whose pause may not have taken effect yet.
pub(crate) async fn resume(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    if !body.is_empty() {
        return Err(Error::bad_request("the request takes no body"));
    }
    Press::Resume.answer(app, sid).await
}

/// The one member `name` of `body`, which must be a boolean.
pub(super) fn flag(body: &Fields, name: &str) -> Result<bool, Error> {
    match body.get(name) {
        Some(Value::Bool(value)) if body.len() == 1 => Ok(*value),
        _ => Err(Error::bad_request(format!(
            "the request must be {{\"{name}\": true}} or {{\"{name}\": false}}"
        ))),
    }
}

/// A press of a button for one session.
#[derive(Debug, Clone, Copy)]
enum Press {
    Pause { force: bool },
    Resume,
}

impl Press {
    /// Carries out the press and records it, or its refusal, as one event.
    async fn answer(self, app: Arc<AppState>, sid: Id) -> Result<Value, Error> {
        match self.carry_out(&app, &sid).await {
            Ok(shown) => {
                typed_delivery::start(&app, &sid);
                Ok(json!({ "pause": shown }))
            }
            Err(refusal) => {
                if let Some((status, message)) = refusal.reply()
                    && matches!(
                        status,
                        StatusCode::CONFLICT | StatusCode::SERVICE_UNAVAILABLE
                    )
                {
                    let event = self.event(
                        &sid,
                        "refused",
                        [
                            ("error", message.into()),
                            ("status", status.as_u16().into()),
                        ],
                    );
                    app.with_lock(move |locked| {
                        locked.record(event.into());
                        Ok(())
                    })
                    .await?;
                }
                Err(refusal)
            }
        }
    }

    async fn carry_out(self, app: &Arc<AppState>, sid: &Id) -> Result<Option<ShownPause>, Error> {
        let looked_up = sid.clone();
        app.with_lock(move |locked| {
            let board = locked.load(&looked_up)?;
            self.check(locked, &looked_up, &board)
        })
        .await?;
        ask(app, sid).await.map_err(|refusal| match refusal {
            Refusal::NotControllable => CANNOT_BE_PAUSED,
            Refusal::Ended => self.refusal_of_ended(),
            refusal @ (Refusal::Board(_) | Refusal::NotAnswering) => refusal.into(),
        })?;
        let sid = sid.clone();
        app.with_lock(move |locked| self.record(locked, &sid)).await
    }

    /// Refuses the press unless the session can take it.
    fn check(self, locked: &Locked<'_>, sid: &Id, board: &Board) -> Result<(), Error> {
        if matches!(self, Self::Resume) && !pause::exists(board) {
            return Err(NOT_PAUSED);
        }
        if !locked.store().is_live(sid.as_str())? {
            return Err(self.refusal_of_ended());
        }
        if !can_be_paused(locked, sid.as_str(), board) {
            return Err(CANNOT_BE_PAUSED);
        }
        Ok(())
    }

    const fn refusal_of_ended(self) -> Error {
        match self {
            Self::Pause { .. } => CANNOT_BE_PAUSED,
            Self::Resume => NOT_RUNNING,
        }
    }

    /// Records the press on the board, once more checked, and answers the pause it leaves.
    fn record(self, locked: &mut Locked<'_>, sid: &Id) -> Result<Option<ShownPause>, Error> {
        let mut board = locked.load(sid)?;
        self.check(locked, sid, &board)?;
        let changed = match self {
            Self::Pause { force } => pause::press(&mut board, sid.as_str(), force, locked.at()),
            Self::Resume => pause::resume(&mut board, sid.as_str(), locked.at()),
        }
        .changed;
        if changed {
            locked.save(sid.as_str(), &board)?;
        }
        let shown = locked.shown_pause(sid.as_str(), &board, true);
        let outcome = match &shown {
            None => "pause_ended",
            Some(shown) if shown.facts.held => "held",
            Some(_) if changed => "asked",
            Some(_) => "unchanged",
        };
        locked.record(self.event(sid, outcome, []).into());
        Ok(shown)
    }

    fn event(
        self,
        sid: &Id,
        outcome: &'static str,
        more: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> PendingEvent {
        let (name, force) = match self {
            Self::Pause { force } => ("pause_requested", Some(force)),
            Self::Resume => ("resume_requested", None),
        };
        let mut fields = vec![("session", sid.as_str().into())];
        fields.extend(force.map(|force| ("force", force.into())));
        fields.extend([("from", FROM.into()), ("outcome", outcome.into())]);
        fields.extend(more);
        PendingEvent::new(name, fields)
    }
}

/// Whether a live session can be typed to and is not being ended.
fn can_be_paused(locked: &Locked<'_>, sid: &str, board: &Board) -> bool {
    board.link().is_some_and(|link| link.takes_deliveries)
        && !locked.app().endings().is_under_way(sid)
}

/// Asks the session host of the session whether it is there.
async fn ask(app: &Arc<AppState>, sid: &Id) -> Result<(), Refusal> {
    controllable::resolve(app, sid).await?.info().await?;
    Ok(())
}

/// Where a live session stands towards a pause of all sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    AlreadyPaused,
    CannotBePaused,
    Idle,
    AtWork,
}

impl Standing {
    fn of(locked: &Locked<'_>, sid: &str, board: &Board) -> Self {
        if pause::exists(board) {
            return Self::AlreadyPaused;
        }
        if !can_be_paused(locked, sid, board) {
            return Self::CannotBePaused;
        }
        let session = board.session();
        let stored = session.get(DERIVED_STATE);
        let at_work = locked.activities().read(sid, stored, |activity| {
            activity.derived_state().is_some_and(|derived| {
                matches!(
                    derived.condition,
                    Condition::Working(_) | Condition::Blocked(_)
                )
            })
        });
        if at_work { Self::AtWork } else { Self::Idle }
    }
}

/// What a pause of all sessions is asked for.
#[derive(Debug, Clone, Copy)]
struct PauseAll {
    force: bool,
    /// The only session tag whose sessions take part; without one, every session does.
    tag: Option<SessionTag>,
}

impl PauseAll {
    fn parse(body: &Fields) -> Result<Self, Error> {
        let refused = || {
            Error::bad_request(
                "the request must be {\"force\": true|false} \
                 or {\"force\": true|false, \"tag\": \"<a session tag>\"}",
            )
        };
        let Some(&Value::Bool(force)) = body.get("force") else {
            return Err(refused());
        };
        let tag = body
            .get("tag")
            .map(|word| {
                word.as_str()
                    .and_then(SessionTag::from_word)
                    .ok_or_else(refused)
            })
            .transpose()?;
        if body.len() != 1 + usize::from(tag.is_some()) {
            return Err(refused());
        }
        Ok(Self { force, tag })
    }

    /// Whether the session of this board takes part.
    fn is_for(self, board: &Board) -> bool {
        self.tag
            .is_none_or(|tag| SessionTag::of(board.session().into_fields()) == Some(tag))
    }
}

/// Why a pause of all sessions did not reach a session at work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotReached {
    NotAnswering,
    NotSaved,
}

impl NotReached {
    const fn kind(self) -> &'static str {
        match self {
            Self::NotAnswering => "not_answering",
            Self::NotSaved => "not_saved",
        }
    }

    fn reason(self) -> String {
        match self {
            Self::NotAnswering => Refusal::NotAnswering.to_string(),
            Self::NotSaved => "the pause could not be saved".to_owned(),
        }
    }
}

/// What a pause of all sessions did, by session.
#[derive(Debug, Default)]
struct PausedAll {
    asked: Vec<Id>,
    held: Vec<Id>,
    not_reached: Vec<(Id, NotReached)>,
    already_paused: usize,
    cannot_be_paused: usize,
    idle: usize,
    starting: usize,
}

impl PausedAll {
    /// Records the press on the board of the session and files the session under what came of it.
    fn press(&mut self, locked: &Locked<'_>, sid: Id, mut board: Board, force: bool) {
        let pressed = pause::press(&mut board, sid.as_str(), force, locked.at());
        if pressed.changed
            && let Err(error) = locked.save(sid.as_str(), &board)
        {
            tracing::error!("cannot save the pause of session {sid}:\n{}", chain(&error));
            self.not_reached.push((sid, NotReached::NotSaved));
        } else if locked.has_open_question(sid.as_str(), &board) {
            self.held.push(sid);
        } else {
            self.asked.push(sid);
        }
    }

    fn event(&self, request: PauseAll) -> PendingEvent {
        let sids = |sessions: &[Id]| sessions.iter().map(Id::as_str).collect::<Vec<_>>().into();
        let not_reached: Vec<&str> = self
            .not_reached
            .iter()
            .map(|(sid, _)| sid.as_str())
            .collect();
        let not_saved: Vec<&str> = self
            .not_reached
            .iter()
            .filter(|(_, why)| *why == NotReached::NotSaved)
            .map(|(sid, _)| sid.as_str())
            .collect();
        let mut fields = vec![("force", request.force.into())];
        fields.extend(request.tag.map(|tag| ("tag", tag.word().into())));
        fields.extend([
            ("from", FROM.into()),
            ("outcome", "accepted".into()),
            ("asked", sids(&self.asked)),
            ("held", sids(&self.held)),
            ("notReached", not_reached.into()),
            ("notSaved", not_saved.into()),
        ]);
        PendingEvent::new("pause_all_requested", fields)
    }

    fn reply(&self, locked: &Locked<'_>) -> Value {
        let named =
            |sid: &Id| json!({"sid": sid.as_str(), "title": locked.displayed_title(sid.as_str())});
        let all_named = |sessions: &[Id]| sessions.iter().map(named).collect::<Vec<_>>();
        let not_reached: Vec<Value> = self
            .not_reached
            .iter()
            .map(|(sid, why)| {
                let mut session = named(sid);
                session["reason"] = why.reason().into();
                session["kind"] = why.kind().into();
                session
            })
            .collect();
        json!({
            "asked": all_named(&self.asked),
            "held": all_named(&self.held),
            "notReached": not_reached,
            "leftAlone": {
                "idle": self.idle,
                "alreadyPaused": self.already_paused,
                "cannotBePaused": self.cannot_be_paused,
                "starting": self.starting,
            },
        })
    }
}

/// Pauses every session at work, or only those of one session tag:
/// `{"force": true|false}` or `{"force": true|false, "tag": "<word>"}`.
pub(crate) async fn pause_all(app: Arc<AppState>, body: &Fields) -> Result<Value, Error> {
    let request = PauseAll::parse(body)?;
    // A starting session has no session tag, so a pause of one tag asks none of them.
    let answering = match app.config.control_sockets.clone() {
        Some(path) if request.tag.is_none() => app.starting.ask(&SocketDirectory::new(path)).await,
        _ => Answering::default(),
    };
    // Idle sessions are asked too: one of them may be at work once all have answered.
    let candidates = app
        .with_lock(move |locked| candidates(locked, request))
        .await?;
    let answers: HashMap<Id, bool> = join_all(candidates.into_iter().map(|sid| {
        let app = &app;
        async move {
            let answers = ask(app, &sid).await.is_ok();
            (sid, answers)
        }
    }))
    .await
    .into_iter()
    .collect();
    let (to_type, reply) = app
        .with_lock(move |locked| {
            let paused = press_all(locked, request, &answers, &answering)?;
            let reply = paused.reply(locked);
            Ok((paused.asked, reply))
        })
        .await?;
    for sid in &to_type {
        typed_delivery::start(&app, sid);
    }
    Ok(reply)
}

/// The sessions that take part whose session hosts are to be asked.
fn candidates(locked: &mut Locked<'_>, request: PauseAll) -> Result<Vec<Id>, Error> {
    let mut candidates = Vec::new();
    for (sid, board) in live_boards(locked, request)? {
        if matches!(
            Standing::of(locked, sid.as_str(), &board),
            Standing::AtWork | Standing::Idle
        ) {
            candidates.push(sid);
        }
    }
    Ok(candidates)
}

/// The boards of the live sessions that take part.
fn live_boards(
    locked: &mut Locked<'_>,
    request: PauseAll,
) -> Result<Vec<(Id, Board)>, StoreError> {
    let mut live = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let (Some(id), Ok(board)) = (Id::parse(&sid), board) else {
            continue;
        };
        if request.is_for(&board) && locked.store().is_live(&sid)? {
            live.push((id, board));
        }
    }
    Ok(live)
}

/// Records the press for every session at work that takes part and whose session host answered.
///
/// Whatever can fail the request comes before the first save, so that no error hides a pause that
/// was recorded.
fn press_all(
    locked: &mut Locked<'_>,
    request: PauseAll,
    answers: &HashMap<Id, bool>,
    answering: &Answering,
) -> Result<PausedAll, Error> {
    let boards = live_boards(locked, request)?;
    let starting = locked
        .app()
        .starting
        .listed(answering, |name| {
            locked.linked_session(name).map(|session| session.is_some())
        })?
        .len();
    let mut all = PausedAll {
        starting,
        ..PausedAll::default()
    };
    for (sid, board) in boards {
        match Standing::of(locked, sid.as_str(), &board) {
            Standing::AlreadyPaused => all.already_paused += 1,
            Standing::CannotBePaused => all.cannot_be_paused += 1,
            Standing::Idle => all.idle += 1,
            Standing::AtWork => match answers.get(&sid) {
                // It could not be paused yet when the session hosts were asked, so nothing is
                // known of its own.
                None => {}
                Some(false) => all.not_reached.push((sid, NotReached::NotAnswering)),
                Some(true) => all.press(locked, sid, board, request.force),
            },
        }
    }
    locked.record(all.event(request).into());
    Ok(all)
}

/// Why a page may not offer to pause the session, `None` when it may.
pub(super) fn why_not_pausable(board: &Board, is_live: bool) -> Option<&'static str> {
    if !is_live {
        return Some("not_live");
    }
    match board.link() {
        None => Some("not_launched"),
        Some(link) if !link.takes_deliveries => Some("takes_no_messages"),
        Some(_) => None,
    }
}

/// What the session controls say of pausing a session, which cannot be done for the reason `why`.
pub(super) fn controls(why: Option<&'static str>) -> Fields {
    let mut controls = Fields::new();
    controls.insert("pausable".to_owned(), why.is_none().into());
    if let Some(why) = why {
        controls.insert("why".to_owned(), why.into());
    }
    controls
}
