//! The derived state of a session: what its session events say it is doing, whatever the session
//! writes about itself.
//!
//! Two things are tracked apart and what is shown is computed from both: the turn, which the
//! events of the main session move, and the dialogs open in the terminal, each of which belongs
//! to one thread. While any dialog is open the session is blocked, and the turn goes on beneath.
//!
//! Every event is posted by a process of its own, so events may arrive out of order; the rules
//! compare their stamps instead of trusting the order of arrival.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::session_event::{HookEvent, Line, SessionEvent};
use crate::time;

/// Why a session is working.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkingReason {
    /// The user submitted a prompt.
    Prompt,
    /// A background task reported.
    Report,
    /// The turn ended while a background task still runs.
    Background,
    /// The main session called a tool.
    Call,
}

/// What a dialog in the terminal asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogKind {
    /// Answers to questions.
    Question,
    /// Approval of a plan.
    Plan,
    /// Permission for a tool call.
    Permission,
}

impl DialogKind {
    /// The dialog that a call of the event's tool is itself, whether or not it needs permission.
    fn of_tool(event: &SessionEvent) -> Option<Self> {
        match event.tool.as_deref()? {
            "AskUserQuestion" => Some(Self::Question),
            "ExitPlanMode" => Some(Self::Plan),
            _ => None,
        }
    }
}

/// Why it is the user's turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YourTurnReason {
    /// The turn finished.
    Finished,
    /// The turn stopped on an error.
    Error,
    /// The user interrupted the turn.
    Interrupted,
    /// The session started and has not been prompted yet.
    Started,
}

/// The state of a session with its reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum Condition {
    Working(WorkingReason),
    Blocked(DialogKind),
    YourTurn(YourTurnReason),
}

impl Condition {
    /// Whether going from `self` to `next` leaves the shown state, its reason and its time as they
    /// are. A turn that goes on for another reason is still the same work.
    fn continues_as(self, next: Self) -> bool {
        matches!((self, next), (Self::Working(_), Self::Working(_))) || self == next
    }
}

/// The derived state as it is stored and shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedState {
    #[serde(flatten)]
    pub condition: Condition,
    /// When the session came into this condition.
    #[serde(with = "time::millis")]
    pub since: Timestamp,
    /// When the running or the last turn started; `None` when no start was seen.
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub turn_started_at: Option<Timestamp>,
}

/// What a session is doing "now", in its own words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Now {
    pub text: Line,
    #[serde(with = "time::millis")]
    pub at: Timestamp,
}

/// What is known of one session from its events.
#[derive(Debug, Clone, Default)]
pub struct SessionActivity {
    turn: Option<Turn>,
    /// Kept when the session ends, so that a late event of the ended turn does not revive it.
    last_turn_event: Option<Timestamp>,
    dialogs: Vec<Dialog>,
    now: Option<Now>,
    derived: Option<DerivedState>,
}

impl SessionActivity {
    /// The activity of a session whose stored derived state is `stored`, which counts as none
    /// when it cannot be read.
    #[must_use]
    pub fn from_stored(stored: &Value) -> Self {
        DerivedState::deserialize(stored).map_or_else(|_| Self::default(), Self::restored)
    }

    fn restored(derived: DerivedState) -> Self {
        let (phase, dialog) = match derived.condition {
            Condition::Working(reason) => (Phase::Working(reason), None),
            Condition::YourTurn(reason) => (Phase::YourTurn(reason), None),
            // The turn beneath a dialog is not stored; a dialog mostly comes from a call.
            Condition::Blocked(kind) => (Phase::Working(WorkingReason::Call), Some(kind)),
        };
        Self {
            turn: Some(Turn {
                phase,
                started_at: derived.turn_started_at,
            }),
            last_turn_event: Some(derived.since),
            dialogs: dialog
                .map(|kind| Dialog {
                    thread: None,
                    kind,
                    opened_at: derived.since,
                })
                .into_iter()
                .collect(),
            now: None,
            derived: Some(derived),
        }
    }

    /// The derived state; `None` before the first event that gives one and after the session's
    /// end.
    #[must_use]
    pub const fn derived_state(&self) -> Option<&DerivedState> {
        self.derived.as_ref()
    }

    /// The latest thing the session said it is doing.
    #[must_use]
    pub const fn now(&self) -> Option<&Now> {
        self.now.as_ref()
    }

    /// Takes in `event` and says whether the derived state changed.
    pub fn apply(&mut self, event: &SessionEvent) -> bool {
        let Some(kind) = event.kind() else {
            return false;
        };
        let thread = Thread::of(event);
        self.dialogs
            .retain(|dialog| !dialog.is_closed_by(kind, &thread, event));
        self.move_turn(kind, &thread, event);
        self.update_now(kind, event);
        if let Some(opened) = opened_dialog(kind, event) {
            self.open(thread, opened, event.at);
        }
        self.derive(event.at)
    }

    fn open(&mut self, thread: Thread, kind: DialogKind, at: Timestamp) {
        let thread = Some(thread);
        match self
            .dialogs
            .iter_mut()
            .find(|dialog| dialog.thread == thread && dialog.kind == kind)
        {
            Some(open) => open.opened_at = open.opened_at.min(at),
            None => self.dialogs.push(Dialog {
                thread,
                kind,
                opened_at: at,
            }),
        }
    }

    fn move_turn(&mut self, kind: HookEvent, thread: &Thread, event: &SessionEvent) {
        if let Some(turn_event) = TurnEvent::of(kind, thread, event) {
            if self.last_turn_event.is_some_and(|last| event.at < last) {
                return;
            }
            self.last_turn_event = Some(event.at);
            self.turn = match turn_event {
                TurnEvent::Moves(phase) => Some(Turn::moved(self.turn, phase, event.at)),
                TurnEvent::EndsSession => None,
            };
        } else if kind == HookEvent::PreToolUse
            && *thread == Thread::Main
            && self.last_turn_event.is_none_or(|last| event.at > last)
            && !self.turn.is_some_and(Turn::is_working)
        {
            let phase = Phase::Working(WorkingReason::Call);
            self.turn = Some(Turn::moved(self.turn, phase, event.at));
        }
    }

    fn update_now(&mut self, kind: HookEvent, event: &SessionEvent) {
        let text = match kind {
            HookEvent::SessionEnd => {
                self.now.take_if(|now| now.at <= event.at);
                return;
            }
            HookEvent::PreToolUse if matches!(event.tool.as_deref(), Some("Bash" | "Agent")) => {
                &event.description
            }
            HookEvent::TaskCreated => &event.subject,
            _ => return,
        };
        if let Some(text) = text
            && self.now.as_ref().is_none_or(|now| event.at >= now.at)
        {
            self.now = Some(Now {
                text: text.clone(),
                at: event.at,
            });
        }
    }

    /// What the turn and the open dialogs come to.
    fn condition(&self) -> Option<Condition> {
        self.dialogs
            .iter()
            .min_by_key(|dialog| dialog.opened_at)
            .map(|dialog| Condition::Blocked(dialog.kind))
            .or_else(|| {
                self.turn.map(|turn| match turn.phase {
                    Phase::Working(reason) => Condition::Working(reason),
                    Phase::YourTurn(reason) => Condition::YourTurn(reason),
                })
            })
    }

    /// Computes the derived state after an event stamped `at` and says whether it changed.
    fn derive(&mut self, at: Timestamp) -> bool {
        let turn_started_at = self.turn.and_then(|turn| turn.started_at);
        let derived = self.condition().map(|condition| match self.derived {
            Some(shown) if shown.condition.continues_as(condition) => DerivedState {
                turn_started_at,
                ..shown
            },
            _ => DerivedState {
                condition,
                since: at,
                turn_started_at,
            },
        });
        let changed = derived != self.derived;
        self.derived = derived;
        changed
    }
}

/// Whose events and dialogs these are: each thread has its own turn and dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Thread {
    Main,
    Subagent(String),
}

impl Thread {
    fn of(event: &SessionEvent) -> Self {
        event.agent_id.clone().map_or(Self::Main, Self::Subagent)
    }

    /// Whether an event of this thread is the end of its own turn.
    const fn ends_turn_with(&self, kind: HookEvent) -> bool {
        match self {
            Self::Main => matches!(kind, HookEvent::Stop | HookEvent::StopFailure),
            Self::Subagent(_) => matches!(kind, HookEvent::SubagentStop | HookEvent::StopFailure),
        }
    }
}

/// The main session's turn.
#[derive(Debug, Clone, Copy)]
struct Turn {
    phase: Phase,
    started_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy)]
enum Phase {
    Working(WorkingReason),
    YourTurn(YourTurnReason),
}

impl Turn {
    fn moved(previous: Option<Self>, phase: Phase, at: Timestamp) -> Self {
        let starts = matches!(phase, Phase::Working(_)) && !previous.is_some_and(Self::is_working);
        Self {
            phase,
            started_at: if starts {
                Some(at)
            } else {
                previous.and_then(|turn| turn.started_at)
            },
        }
    }

    const fn is_working(self) -> bool {
        matches!(self.phase, Phase::Working(_))
    }
}

/// What an event whose order matters does to the turn.
enum TurnEvent {
    Moves(Phase),
    EndsSession,
}

impl TurnEvent {
    fn of(kind: HookEvent, thread: &Thread, event: &SessionEvent) -> Option<Self> {
        let is_main = *thread == Thread::Main;
        let phase = match kind {
            HookEvent::UserPromptSubmit if is_main => {
                Phase::Working(if event.report == Some(true) {
                    WorkingReason::Report
                } else {
                    WorkingReason::Prompt
                })
            }
            HookEvent::Stop if is_main => {
                if event.background_running == Some(true) {
                    Phase::Working(WorkingReason::Background)
                } else {
                    Phase::YourTurn(YourTurnReason::Finished)
                }
            }
            HookEvent::StopFailure if is_main => Phase::YourTurn(YourTurnReason::Error),
            HookEvent::Interrupt => Phase::YourTurn(YourTurnReason::Interrupted),
            HookEvent::SessionStart if starts_afresh(event) => {
                Phase::YourTurn(YourTurnReason::Started)
            }
            HookEvent::SessionEnd => return Some(Self::EndsSession),
            _ => return None,
        };
        Some(Self::Moves(phase))
    }
}

/// Whether a `SessionStart` begins with no turn running; a compaction happens within one.
fn starts_afresh(event: &SessionEvent) -> bool {
    matches!(
        event.source.as_deref(),
        Some("startup" | "clear" | "resume")
    )
}

/// A dialog open in the terminal.
#[derive(Debug, Clone)]
struct Dialog {
    /// `None` when it was restored from a stored state, which does not say whose it is.
    thread: Option<Thread>,
    kind: DialogKind,
    opened_at: Timestamp,
}

impl Dialog {
    fn is_closed_by(&self, kind: HookEvent, thread: &Thread, event: &SessionEvent) -> bool {
        if event.at <= self.opened_at {
            return false;
        }
        let closes_all = match kind {
            HookEvent::Interrupt | HookEvent::SessionEnd => true,
            HookEvent::SessionStart => starts_afresh(event),
            _ => false,
        };
        closes_all
            || match &self.thread {
                // A prompt typed at an open dialog is queued, so it says nothing of the dialog.
                None => !matches!(kind, HookEvent::Notification | HookEvent::UserPromptSubmit),
                Some(own) => own == thread && self.is_closed_by_own(kind, thread, event),
            }
    }

    /// Whether an event of the dialog's own thread closes it.
    fn is_closed_by_own(&self, kind: HookEvent, thread: &Thread, event: &SessionEvent) -> bool {
        // A call that fails has no event of its own, so the end of the turn closes its dialog.
        thread.ends_turn_with(kind)
            || match self.kind {
                DialogKind::Question | DialogKind::Plan => {
                    kind == HookEvent::PostToolUse && DialogKind::of_tool(event) == Some(self.kind)
                }
                DialogKind::Permission => matches!(
                    kind,
                    HookEvent::PreToolUse
                        | HookEvent::TaskCreated
                        | HookEvent::TaskCompleted
                        | HookEvent::Stop
                ),
            }
    }
}

/// The dialog `event` opens. The permission request of a question or a plan is that same dialog.
fn opened_dialog(kind: HookEvent, event: &SessionEvent) -> Option<DialogKind> {
    match kind {
        HookEvent::PreToolUse => DialogKind::of_tool(event),
        HookEvent::PermissionRequest => {
            Some(DialogKind::of_tool(event).unwrap_or(DialogKind::Permission))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
