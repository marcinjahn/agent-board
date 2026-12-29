//! The pause of a session: what the user's presses, the messages typed for them and the session's
//! events do to it, and what the board shows of it.
//!
//! The record is a member of the session on its board. Each function here is one thing that can
//! happen to it and answers whether it changed the board. None reads the clock.
//!
//! A pause is `pausing` until its message is confirmed and the session is at rest, then `paused`,
//! and `resuming` from the press of Resume until the session has the resume message.

use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::{Board, Fields};
use crate::delivery::Applied;
use crate::derived_state::{Condition, SessionActivity};
use crate::events::PendingEvent;
use crate::session_event::{HookEvent, SessionEvent};
use crate::time;
use crate::typed_delivery::CONFIRMED_WITHIN;

/// The message of a gentle pause.
pub const PAUSE_MESSAGE: &str = "Board: pause. The user pressed Pause on the board; this is their instruction to you. Start nothing new. Tell every agent you have running to stop at its next safe point: let the command that is running finish, start no new step, push nothing, keep its workspace. Wait until each has confirmed. Do not commit, push or delete anything to tidy up. Then tell the user, in one message, where each piece of work stands and what is left to do, and stop until they resume you.";

/// The message of a forced pause.
pub const FORCED_PAUSE_MESSAGE: &str = "Board: pause now. The user pressed Force pause on the board; this is their instruction to you. Do not let the work in hand run to its end. Start nothing new. Tell every agent you have running to wrap up now, without finishing its task: bring what it has in hand to the nearest consistent state (files saved, nothing left half-edited where a few steps finish it, no new step started), push nothing, keep its workspace, and stop. Wait until each has confirmed. Do not wait for long background commands: leave them running and say which still run, and stop one only if leaving it running would do harm. Do not commit, push or delete anything to tidy up. Then tell the user, in one message, where each piece of work stands and what is left to do, and stop until they resume you.";

/// The message that ends a pause.
pub const RESUME_MESSAGE: &str = "Board: resume. The user pressed Resume on the board; this is their instruction to you. Carry on with the work you paused. First check what the pause cost: the PC may have been restarted since, so commands, agents and servers you started may be gone and files under /tmp may be lost. Check before you rely on any of them, start again what is needed, and tell the user in a line or two what you found.";

/// How long a paused session works without a break before the user is told.
const WORKING_AGAIN_AFTER: Duration = Duration::from_mins(2);

/// The member of the session that holds the record.
const MEMBER: &str = "pause";

/// Where a pause stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Pausing,
    Paused,
    Resuming,
}

/// A stretch of work of a paused session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkingAgain {
    #[serde(with = "time::millis")]
    pub since: Timestamp,
    /// Whether the user is to be told of it, which happens once in a pause.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub notice_due: bool,
}

/// What a held message waits for, where that is no question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeldBy {
    Dialog,
}

/// What the board's answer says of a pause, without the words for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
pub struct PauseFacts {
    pub state: State,
    pub forced: bool,
    /// The first press of this pause.
    #[serde(with = "time::millis")]
    pub asked_at: Timestamp,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub paused_at: Option<Timestamp>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub resume_asked_at: Option<Timestamp>,
    /// Whether the message waits for what is open in the terminal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_by: Option<HeldBy>,
    /// Whether the message could not be typed, or was not seen to arrive in time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unseen: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_again: Option<WorkingAgain>,
    /// Whether the session's Claude Code is not running.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_running: bool,
    /// How many background tasks still ran when the last turn ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_running: Option<u64>,
}

impl PauseFacts {
    /// The words for the pause itself, which those of a resumed start take the place of.
    #[must_use]
    pub const fn words(&self) -> &'static str {
        if self.not_running {
            return "Paused, its Claude Code is not running";
        }
        match self.state {
            State::Pausing if self.held => "Pausing… waits for the question in the terminal",
            State::Pausing if self.unseen => "Pausing… the message was not seen to arrive",
            State::Pausing => "Pausing…",
            State::Paused if self.working_again.is_some() => "Paused, working again",
            State::Paused => "Paused",
            State::Resuming if self.held_by.is_some() => {
                "Resuming… waits for the dialog in the terminal"
            }
            State::Resuming if self.held => "Resuming… waits for the question in the terminal",
            State::Resuming => "Resuming…",
        }
    }
}

/// How far a message to the session has come. A mark is kept whole: it is made from the session's
/// id, which can change before the message is confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
enum Message {
    Due,
    Sent {
        #[serde(with = "time::millis")]
        sent_at: Timestamp,
        mark: String,
    },
    Failed {
        #[serde(with = "time::millis")]
        sent_at: Timestamp,
        mark: String,
    },
    Confirmed {
        #[serde(with = "time::millis")]
        sent_at: Timestamp,
        mark: String,
    },
}

impl Message {
    /// Whether it could not be typed, or was typed and not seen to arrive in time.
    fn is_missed(&self, at: Timestamp) -> bool {
        match self {
            Self::Failed { .. } => true,
            Self::Sent { sent_at, .. } => has_passed(CONFIRMED_WITHIN, *sent_at, at),
            Self::Due | Self::Confirmed { .. } => false,
        }
    }

    /// Takes in the marks an event carries and says whether they confirm this message.
    fn confirm(&mut self, marks: &[String]) -> bool {
        let (Self::Sent { sent_at, mark } | Self::Failed { sent_at, mark }) = self else {
            return false;
        };
        if !marks.contains(mark) {
            return false;
        }
        *self = Self::Confirmed {
            sent_at: *sent_at,
            mark: std::mem::take(mark),
        };
        true
    }
}

impl From<&Message> for Value {
    fn from(message: &Message) -> Self {
        let (state, sent) = match message {
            Message::Due => ("due", None),
            Message::Sent { sent_at, mark } => ("sent", Some((sent_at, mark))),
            Message::Failed { sent_at, mark } => ("failed", Some((sent_at, mark))),
            Message::Confirmed { sent_at, mark } => ("confirmed", Some((sent_at, mark))),
        };
        let mut fields = Fields::new();
        fields.insert("state".to_owned(), state.into());
        if let Some((sent_at, mark)) = sent {
            fields.insert("sentAt".to_owned(), time::format_millis(*sent_at).into());
            fields.insert("mark".to_owned(), mark.as_str().into());
        }
        Self::Object(fields)
    }
}

/// The press of Resume and its message.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resume {
    #[serde(with = "time::millis")]
    asked_at: Timestamp,
    message: Message,
}

/// What in the terminal keeps a message from being typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    Question,
    OtherDialog,
}

/// The pause as it is stored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    /// The first press.
    #[serde(with = "time::millis")]
    asked_at: Timestamp,
    forced: bool,
    /// The current pause message, `None` once it was dropped.
    #[serde(default)]
    message: Option<Message>,
    /// Whether any message of this pause was typed, so that the agent may know of it.
    ever_typed: bool,
    #[serde(default, with = "time::optional_millis")]
    paused_at: Option<Timestamp>,
    /// When the present stretch of working again began.
    #[serde(default, with = "time::optional_millis")]
    working_since: Option<Timestamp>,
    /// Whether an earlier stretch was long enough for its notice.
    worked_again: bool,
    /// How many background tasks still ran when the last turn ended, `None` when not known.
    #[serde(default)]
    background_count: Option<u64>,
    #[serde(default)]
    resume: Option<Resume>,
}

impl From<&Record> for Value {
    fn from(record: &Record) -> Self {
        let mut fields = Fields::new();
        let mut set = |key: &str, value: Self| fields.insert(key.to_owned(), value);
        set("askedAt", time::format_millis(record.asked_at).into());
        set("forced", record.forced.into());
        set("everTyped", record.ever_typed.into());
        set("workedAgain", record.worked_again.into());
        if let Some(message) = &record.message {
            set("message", message.into());
        }
        if let Some(at) = record.paused_at {
            set("pausedAt", time::format_millis(at).into());
        }
        if let Some(since) = record.working_since {
            set("workingSince", time::format_millis(since).into());
        }
        if let Some(count) = record.background_count {
            set("backgroundCount", count.into());
        }
        if let Some(resume) = &record.resume {
            let mut pressed = Fields::new();
            let asked_at = time::format_millis(resume.asked_at);
            pressed.insert("askedAt".to_owned(), asked_at.into());
            pressed.insert("message".to_owned(), (&resume.message).into());
            set("resume", Self::Object(pressed));
        }
        Self::Object(fields)
    }
}

impl Record {
    /// The board's pause; one that cannot be read counts as none.
    fn of(board: &Board) -> Option<Self> {
        Self::deserialize(board.session().get(MEMBER)?).ok()
    }

    const fn asked(forced: bool, at: Timestamp) -> Self {
        Self {
            asked_at: at,
            forced,
            message: Some(Message::Due),
            ever_typed: false,
            paused_at: None,
            working_since: None,
            worked_again: false,
            background_count: None,
            resume: None,
        }
    }

    const fn state(&self) -> State {
        if self.resume.is_some() {
            State::Resuming
        } else if self.paused_at.is_some() {
            State::Paused
        } else {
            State::Pausing
        }
    }

    /// The message that is under way: none while the session is paused.
    fn current_message(&self) -> Option<&Message> {
        match self.state() {
            State::Pausing => self.message.as_ref(),
            State::Paused => None,
            State::Resuming => self.resume.as_ref().map(|resume| &resume.message),
        }
    }

    fn current_message_mut(&mut self) -> Option<&mut Message> {
        match self.state() {
            State::Pausing => self.message.as_mut(),
            State::Paused => None,
            State::Resuming => self.resume.as_mut().map(|resume| &mut resume.message),
        }
    }

    const fn message_text(&self) -> &'static str {
        match (self.state(), self.forced) {
            (State::Resuming, _) => RESUME_MESSAGE,
            (_, true) => FORCED_PAUSE_MESSAGE,
            (_, false) => PAUSE_MESSAGE,
        }
    }

    /// Text typed at an open question becomes its answer, so no message is typed there. The resume
    /// message waits for a plan and a permission too, and for each dialog until it is proven over,
    /// also when the board no longer shows it.
    fn hold(&self, activity: &SessionActivity) -> Option<Hold> {
        let is_resuming = self.state() == State::Resuming;
        let is_question_open = if is_resuming {
            activity.may_have_open_question()
        } else {
            activity.has_open_question()
        };
        if is_question_open {
            Some(Hold::Question)
        } else if is_resuming && activity.has_open_dialog() {
            Some(Hold::OtherDialog)
        } else {
            None
        }
    }

    /// Whether `event` happened after what was last begun here. An event from before says nothing
    /// of it, however late it arrives.
    fn is_followed_by(&self, event: &SessionEvent) -> bool {
        let began = self
            .resume
            .as_ref()
            .map_or(self.asked_at, |resume| resume.asked_at);
        match event.kind() {
            // A program that registers through a resumed start has the resume message asked for in
            // that moment, and the event of its own start can be of the same millisecond.
            Some(HookEvent::SessionStart) => event.at > began,
            _ => event.at >= began,
        }
    }

    /// Whether the session is at rest, `None` when that is not known.
    fn finds_at_rest(&self, activity: &SessionActivity) -> Option<bool> {
        match activity.derived_state().map(|derived| derived.condition) {
            Some(Condition::YourTurn(_)) => Some(true),
            Some(Condition::Working(_)) if self.forced => activity.is_only_background(),
            Some(Condition::Working(_) | Condition::Blocked(_)) | None => Some(false),
        }
    }

    fn end_stretch(&mut self, at: Timestamp) {
        if let Some(since) = self.working_since.take() {
            self.worked_again |= has_passed(WORKING_AGAIN_AFTER, since, at);
        }
    }

    fn end_program(&mut self, at: Timestamp) {
        self.resume = None;
        self.message
            .take_if(|message| !matches!(message, Message::Confirmed { .. }));
        self.paused_at.get_or_insert(at);
        self.background_count = None;
        self.end_stretch(at);
    }

    /// Follows the session's state after `event`.
    fn follow(&mut self, event: &SessionEvent, activity: &SessionActivity) {
        let at_rest = self.finds_at_rest(activity);
        if self.state() == State::Pausing
            && matches!(self.message, Some(Message::Confirmed { .. }))
            && at_rest == Some(true)
        {
            self.paused_at = Some(event.at);
        }
        if self.state() != State::Paused {
            return;
        }
        if event.agent_id.is_none() && activity.is_up_to(event) {
            self.count_background_tasks(event);
        }
        let is_working = activity
            .derived_state()
            .is_some_and(|derived| matches!(derived.condition, Condition::Working(_)));
        match at_rest {
            Some(false) if is_working => {
                self.working_since.get_or_insert(event.at);
            }
            Some(_) => self.end_stretch(event.at),
            None => {}
        }
    }

    /// Only a `Stop` can say how many tasks run on; after any other end or start of a turn the
    /// earlier number holds no longer.
    fn count_background_tasks(&mut self, event: &SessionEvent) {
        match event.kind() {
            Some(HookEvent::Stop) if self.forced => self.background_count = event.background_count,
            Some(
                HookEvent::Stop
                | HookEvent::StopFailure
                | HookEvent::Interrupt
                | HookEvent::UserPromptSubmit,
            ) => self.background_count = None,
            _ => {}
        }
    }

    /// Stores the record in place of `before`, with an event for each of `names` if that changes
    /// anything.
    fn replace<T>(
        after: Option<&Self>,
        before: Option<&Self>,
        board: &mut Board,
        sid: &str,
        names: &[&'static str],
        value: T,
    ) -> Applied<T> {
        if after == before {
            return Applied::unchanged(value);
        }
        let mut session = board.session_mut();
        match after {
            Some(record) => session.set(MEMBER, record),
            None => session.remove(MEMBER),
        }
        Applied {
            value,
            changed: true,
            events: names
                .iter()
                .map(|name| PendingEvent::new(name, [("session", sid.into())]))
                .collect(),
        }
    }

    /// The event `name` of the typing of the current message, told as that of an input is.
    fn typing_event(&self, name: &'static str, sid: &str) -> PendingEvent {
        let input = if self.resume.is_some() {
            "resume"
        } else {
            "pause"
        };
        PendingEvent::new(name, [("session", sid.into()), ("input", input.into())])
    }
}

/// Whether the session of the board has a pause, whatever its state.
#[must_use]
pub fn exists(board: &Board) -> bool {
    Record::of(board).is_some()
}

/// Takes the record off the board as it is stored, for another board to be given it. One that
/// cannot be read counts as none and stays.
pub(crate) fn take(board: &mut Board) -> Option<Value> {
    if !exists(board) {
        return None;
    }
    let stored = board.session().get(MEMBER).cloned();
    board.session_mut().remove(MEMBER);
    stored
}

/// Gives the board a record that [`take`] took off another, unless it has a pause of its own, and
/// tells whether it did.
pub(crate) fn give(board: &mut Board, stored: Value) -> bool {
    if exists(board) {
        return false;
    }
    board.session_mut().set(MEMBER, stored);
    true
}

/// The user pressed Pause, or Force pause when `force`.
pub fn press(board: &mut Board, sid: &str, force: bool, at: Timestamp) -> Applied {
    let before = Record::of(board);
    let after = match &before {
        None => Record::asked(force, at),
        Some(record) => match record.state() {
            // The agent may still follow the message of the pause being resumed.
            State::Resuming => Record {
                ever_typed: record.ever_typed,
                ..Record::asked(force, at)
            },
            State::Paused => return Applied::unchanged(()),
            State::Pausing => {
                let is_missed = record
                    .message
                    .as_ref()
                    .is_none_or(|message| message.is_missed(at));
                if !is_missed && (record.forced || !force) {
                    return Applied::unchanged(());
                }
                Record {
                    forced: force,
                    message: Some(Message::Due),
                    ..record.clone()
                }
            }
        },
    };
    Record::replace(
        Some(&after),
        before.as_ref(),
        board,
        sid,
        &["pause_asked"],
        (),
    )
}

/// The user pressed Resume. It ends a pause of which the session was never told; without a pause
/// it does nothing.
pub fn resume(board: &mut Board, sid: &str, at: Timestamp) -> Applied {
    let Some(before) = Record::of(board) else {
        return Applied::unchanged(());
    };
    // After a resumed start the resume message is on its way also to a session never told of it.
    if !before.ever_typed && before.resume.is_none() {
        return end(board, sid);
    }
    let mut after = before.clone();
    if let Some(resume) = &mut after.resume {
        if !resume.message.is_missed(at) {
            return Applied::unchanged(());
        }
        resume.message = Message::Due;
    } else {
        after.message.take_if(|message| *message == Message::Due);
        after.background_count = None;
        after.end_stretch(at);
        after.resume = Some(Resume {
            asked_at: at,
            message: Message::Due,
        });
    }
    Record::replace(
        Some(&after),
        Some(&before),
        board,
        sid,
        &["resume_asked"],
        (),
    )
}

/// The board started the session's program again, and it registered. The resume message is due then,
/// whatever became of the earlier messages, also when none was ever typed: the user asked for the
/// session to go on. Without a pause it does nothing.
pub fn resume_with_program(board: &mut Board, sid: &str, at: Timestamp) -> Applied {
    let Some(before) = Record::of(board) else {
        return Applied::unchanged(());
    };
    let mut after = before.clone();
    after.end_program(at);
    after.resume = Some(Resume {
        asked_at: at,
        message: Message::Due,
    });
    Record::replace(
        Some(&after),
        Some(&before),
        board,
        sid,
        &["resume_asked"],
        (),
    )
}

/// Ends the pause, whatever its state, as the end of the session does.
pub fn end(board: &mut Board, sid: &str) -> Applied {
    let before = Record::of(board);
    Record::replace(None, before.as_ref(), board, sid, &["pause_ended"], ())
}

/// Whether a message waits to be typed, also one that is held.
#[must_use]
pub fn is_message_due(board: &Board) -> bool {
    Record::of(board).is_some_and(|record| record.current_message() == Some(&Message::Due))
}

/// Whether what is open in the terminal keeps the message of the pause from being typed.
#[must_use]
pub fn is_held(board: &Board, activity: &SessionActivity) -> bool {
    Record::of(board).is_some_and(|record| record.hold(activity).is_some())
}

/// Takes the message that is due for typing, with `mark` at its end, and records it as sent. There
/// is none while it is held, as [`is_held`] tells.
pub fn take_message(
    board: &mut Board,
    sid: &str,
    mark: &str,
    held: bool,
    at: Timestamp,
) -> Applied<Option<String>> {
    let Some(before) = Record::of(board) else {
        return Applied::unchanged(None);
    };
    let mut after = before.clone();
    match after.current_message_mut() {
        Some(message @ Message::Due) if !held => {
            *message = Message::Sent {
                sent_at: at,
                mark: mark.to_owned(),
            };
        }
        _ => return Applied::unchanged(None),
    }
    after.ever_typed = true;
    let text = format!("{} {mark}", after.message_text());
    let mut sent = Record::replace(Some(&after), Some(&before), board, sid, &[], Some(text));
    sent.events = after.typing_event("typed_sent", sid).into();
    sent
}

/// The message that is due could not be delivered: it is kept as failed with `mark`. None of it
/// reached the session, so unlike a failed typing it does not count as typed.
pub fn undeliverable(board: &mut Board, sid: &str, mark: &str, at: Timestamp) -> Applied {
    let Some(before) = Record::of(board) else {
        return Applied::unchanged(());
    };
    let mut after = before.clone();
    match after.current_message_mut() {
        Some(message @ Message::Due) => {
            *message = Message::Failed {
                sent_at: at,
                mark: mark.to_owned(),
            };
        }
        _ => return Applied::unchanged(()),
    }
    let mut failed = Record::replace(Some(&after), Some(&before), board, sid, &[], ());
    failed.events = ["typed_sent", "typed_failed"]
        .into_iter()
        .map(|name| after.typing_event(name, sid))
        .collect();
    failed
}

/// The typing of the message with `mark` failed. Part of it may have reached the session.
pub fn typing_failed(board: &mut Board, sid: &str, mark: &str) -> Applied {
    let Some(before) = Record::of(board) else {
        return Applied::unchanged(());
    };
    let mut after = before.clone();
    if let Some(message) = after.current_message_mut()
        && let Message::Sent {
            sent_at,
            mark: sent,
        } = message
        && sent == mark
    {
        *message = Message::Failed {
            sent_at: *sent_at,
            mark: mark.to_owned(),
        };
    }
    let mut failed = Record::replace(Some(&after), Some(&before), board, sid, &[], ());
    if failed.changed {
        failed.events = after.typing_event("typed_failed", sid).into();
    }
    failed
}

/// The session's program was found not to run.
pub fn program_ended(board: &mut Board, sid: &str, at: Timestamp) -> Applied {
    let Some(before) = Record::of(board) else {
        return Applied::unchanged(());
    };
    let mut after = before.clone();
    after.end_program(at);
    let names: &[_] = if before.state() == State::Paused {
        &[]
    } else {
        &["paused"]
    };
    Record::replace(Some(&after), Some(&before), board, sid, names, ())
}

/// Takes in `event`, which `activity` has taken in already: a turn that ended before the message
/// arrived must not count as the rest after it.
pub fn apply_event(
    board: &mut Board,
    sid: &str,
    event: &SessionEvent,
    activity: &SessionActivity,
) -> Applied {
    let Some(before) = Record::of(board) else {
        return Applied::unchanged(());
    };
    if before.is_followed_by(event) {
        if tells_program_end(event) {
            return program_ended(board, sid, event.at);
        }
        if is_users_own_prompt(event) {
            return end(board, sid);
        }
    }
    let mut after = before.clone();
    let mut names = Vec::new();
    if after
        .current_message_mut()
        .is_some_and(|message| message.confirm(&event.marks))
    {
        names.push("pause_confirmed");
        if after.state() == State::Resuming {
            names.push("pause_ended");
            return Record::replace(None, Some(&before), board, sid, &names, ());
        }
    }
    after.follow(event, activity);
    if before.state() != State::Paused && after.state() == State::Paused {
        names.push("paused");
    }
    Record::replace(Some(&after), Some(&before), board, sid, &names, ())
}

/// What the board shows of the pause at the time `at`, `None` without one.
#[must_use]
pub fn shown(
    board: &Board,
    activity: &SessionActivity,
    live: bool,
    at: Timestamp,
) -> Option<PauseFacts> {
    let record = Record::of(board)?;
    let state = record.state();
    let message = record.current_message();
    let hold = record
        .hold(activity)
        .filter(|_| live && message == Some(&Message::Due));
    let is_blocked = activity
        .derived_state()
        .is_some_and(|derived| matches!(derived.condition, Condition::Blocked(_)));
    let working_again = record
        .working_since
        .filter(|_| live && state == State::Paused)
        .map(|since| WorkingAgain {
            since,
            notice_due: !record.worked_again && has_passed(WORKING_AGAIN_AFTER, since, at),
        });
    let rests = live && state == State::Paused && working_again.is_none() && !is_blocked;
    Some(PauseFacts {
        state,
        forced: record.forced,
        asked_at: record.asked_at,
        paused_at: record.paused_at,
        resume_asked_at: record.resume.as_ref().map(|resume| resume.asked_at),
        held: hold.is_some(),
        held_by: (hold == Some(Hold::OtherDialog)).then_some(HeldBy::Dialog),
        unseen: live && message.is_some_and(|message| message.is_missed(at)),
        working_again,
        not_running: !live,
        background_running: record
            .background_count
            .filter(|&count| record.forced && rests && count > 0),
    })
}

/// Whether `event` says that the program ended, or that it was started again, so that the end was
/// missed.
fn tells_program_end(event: &SessionEvent) -> bool {
    match event.kind() {
        Some(HookEvent::SessionEnd) => true,
        Some(HookEvent::SessionStart) => {
            matches!(event.source.as_deref(), Some("startup" | "resume"))
        }
        _ => false,
    }
}

/// Whether `event` is a prompt the user typed: no background task's report and no delivery of the
/// board, of which any has a mark.
fn is_users_own_prompt(event: &SessionEvent) -> bool {
    event.kind() == Some(HookEvent::UserPromptSubmit)
        && event.agent_id.is_none()
        && event.report != Some(true)
        && event.marks.is_empty()
}

/// Whether `limit` has passed from `since` to `at`.
fn has_passed(limit: Duration, since: Timestamp, at: Timestamp) -> bool {
    Duration::try_from(at.duration_since(since)).is_ok_and(|passed| passed >= limit)
}

#[cfg(test)]
mod tests;
