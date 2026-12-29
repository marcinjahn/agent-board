//! The derived state of a session: what its session events say it is doing, whatever the session
//! writes about itself.
//!
//! Two things are tracked apart and what is shown is computed from both: the turn, which the
//! events of the main session move, and the dialogs open in the terminal, each of which belongs
//! to one thread. While any dialog is open the session is blocked, and the turn goes on beneath.
//!
//! What the board shows beside the state follows the same two: each dialog seen to open has a
//! mirrored item, which ends with it, and a finished turn has the excerpt its end brought.
//!
//! Every event is posted by a process of its own, so events may arrive out of order; the rules
//! compare their stamps instead of trusting the order of arrival.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mirrored_item::MirroredItem;
use crate::session_event::{HookEvent, Line, Passage, SessionEvent};
use crate::time;

/// The most mirrored items that are kept after their end.
const MAX_ENDED_ITEMS: usize = 5;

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

/// Whether the turn that the stored derived state `after` tells of started later than what
/// `before` knows: the main turn's next one has begun.
#[must_use]
pub fn begins_turn(before: Option<&Value>, after: Option<&Value>) -> bool {
    // As stored, since the start loses what is finer than a millisecond there.
    let start = |state: Option<&Value>| state.and_then(|state| state.get("turnStartedAt").cloned());
    start(after).is_some_and(|after| start(before) != Some(after))
}

/// What a session is doing "now", in its own words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Now {
    pub text: Line,
    #[serde(with = "time::millis")]
    pub at: Timestamp,
}

/// What the board shows of a session at one time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownActivity {
    pub derived_state: Option<DerivedState>,
    pub now: Option<Now>,
    /// Those of the open dialogs and those that ended just before, oldest opened first.
    pub mirrored_items: Vec<MirroredItem>,
    /// The end of the last message of the turn that finished, while that is what is shown.
    pub excerpt: Option<Passage>,
}

/// What is known of one session from its events.
#[derive(Debug, Clone, Default)]
pub struct SessionActivity {
    turn: Option<Turn>,
    /// Kept when the session ends, so that a late event of the ended turn does not revive it.
    last_turn_event: Option<Timestamp>,
    dialogs: Vec<Dialog>,
    /// The latest items whose dialogs closed, in the order of their ends.
    ended_items: Vec<MirroredItem>,
    /// How many mirrored items were made, which numbers the next one.
    items_made: u64,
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
                excerpt: None,
                only_background: match phase {
                    Phase::Working(_) => None,
                    Phase::YourTurn(_) => Some(false),
                },
            }),
            last_turn_event: Some(derived.since),
            dialogs: dialog
                .map(|kind| Dialog {
                    thread: None,
                    kind,
                    opened_at: derived.since,
                    item: None,
                })
                .into_iter()
                .collect(),
            derived: Some(derived),
            ..Self::default()
        }
    }

    /// The derived state; `None` before the first event that gives one and after the session's
    /// end.
    #[must_use]
    pub const fn derived_state(&self) -> Option<&DerivedState> {
        self.derived.as_ref()
    }

    /// Whether a question is open in the terminal, also behind another dialog.
    #[must_use]
    pub fn has_open_question(&self) -> bool {
        self.dialogs
            .iter()
            .any(|dialog| dialog.kind == DialogKind::Question)
    }

    /// Whether any dialog is open in the terminal, of the session or of one of its subagents.
    #[must_use]
    pub fn has_open_dialog(&self) -> bool {
        !self.dialogs.is_empty()
    }

    /// Whether the turn ended and nothing but its background tasks goes on; `None` when that is
    /// not known. The derived state cannot tell: it keeps the reason the work began with.
    pub(crate) fn is_only_background(&self) -> Option<bool> {
        self.turn
            .as_ref()
            .map_or(Some(false), |turn| turn.only_background)
    }

    /// Whether no event that moves the turn is known that is later than `event`.
    pub(crate) fn is_up_to(&self, event: &SessionEvent) -> bool {
        self.last_turn_event.is_none_or(|last| event.at >= last)
    }

    /// The latest thing the session said it is doing.
    #[must_use]
    pub const fn now(&self) -> Option<&Now> {
        self.now.as_ref()
    }

    /// Everything the board shows of the session at the time `at`.
    #[must_use]
    pub fn shown_at(&self, at: Timestamp) -> ShownActivity {
        ShownActivity {
            derived_state: self.derived,
            now: self.now.clone(),
            mirrored_items: self.mirrored_items(at),
            excerpt: self.excerpt().cloned(),
        }
    }

    fn mirrored_items(&self, at: Timestamp) -> Vec<MirroredItem> {
        let open = self
            .dialogs
            .iter()
            .filter_map(|dialog| dialog.item.as_ref());
        let mut items: Vec<_> = self
            .ended_items
            .iter()
            .chain(open)
            .filter(|item| item.is_readable_at(at))
            .cloned()
            .collect();
        items.sort_by_key(MirroredItem::opening_order);
        items
    }

    fn excerpt(&self) -> Option<&Passage> {
        let finished = Condition::YourTurn(YourTurnReason::Finished);
        self.turn
            .as_ref()
            .filter(|_| {
                self.derived
                    .is_some_and(|shown| shown.condition == finished)
            })?
            .excerpt
            .as_ref()
    }

    /// Takes in `event` and says whether the derived state changed.
    pub fn apply(&mut self, event: &SessionEvent) -> bool {
        let Some(kind) = event.kind() else {
            return false;
        };
        let thread = Thread::of(event);
        self.close_dialogs(kind, &thread, event);
        self.move_turn(kind, &thread, event);
        self.update_now(kind, event);
        if let Some(opened) = opened_dialog(kind, event) {
            self.open(thread, opened, event);
        }
        self.drop_old_items(event.at);
        self.derive(event.at)
    }

    fn close_dialogs(&mut self, kind: HookEvent, thread: &Thread, event: &SessionEvent) {
        for item in &mut self.ended_items {
            item.correct_ending(event);
        }
        let closed = self
            .dialogs
            .extract_if(.., |dialog| dialog.is_closed_by(kind, thread, event));
        self.ended_items.extend(
            closed
                .filter_map(|dialog| dialog.item)
                .map(|item| item.ended_by(event)),
        );
    }

    fn open(&mut self, thread: Thread, kind: DialogKind, event: &SessionEvent) {
        let thread = Some(thread);
        let open = self
            .dialogs
            .iter_mut()
            .find(|dialog| dialog.thread == thread && dialog.kind == kind);
        if let Some(dialog) = open {
            dialog.opened_at = dialog.opened_at.min(event.at);
            if let Some(item) = &mut dialog.item {
                if item.gives_way_to(event) {
                    let next = MirroredItem::opened_by(event, kind, self.items_made);
                    self.items_made += 1;
                    let previous = std::mem::replace(item, next);
                    self.ended_items.push(previous.replaced_by(event));
                } else {
                    item.fill_in(event);
                }
            }
        } else {
            self.dialogs.push(Dialog {
                thread,
                kind,
                opened_at: event.at,
                item: Some(MirroredItem::opened_by(event, kind, self.items_made)),
            });
            self.items_made += 1;
        }
    }

    /// Forgets the ended items that are no longer shown at the time `at`.
    fn drop_old_items(&mut self, at: Timestamp) {
        self.ended_items.retain(|item| item.is_readable_at(at));
        self.ended_items
            .sort_by_key(|item| item.ended.as_ref().map(|ended| ended.at));
        let excess = self.ended_items.len().saturating_sub(MAX_ENDED_ITEMS);
        self.ended_items.drain(..excess);
    }

    fn move_turn(&mut self, kind: HookEvent, thread: &Thread, event: &SessionEvent) {
        if let Some(turn_event) = TurnEvent::of(kind, thread, event) {
            if self.last_turn_event.is_some_and(|last| event.at < last) {
                return;
            }
            self.last_turn_event = Some(event.at);
            self.turn = match turn_event {
                TurnEvent::Moves(phase) => Some(Turn {
                    excerpt: phase.is_finished().then(|| event.excerpt.clone()).flatten(),
                    ..Turn::moved(self.turn.as_ref(), phase, event.at)
                }),
                TurnEvent::EndsSession => None,
            };
        } else if kind == HookEvent::PreToolUse
            && *thread == Thread::Main
            && self.last_turn_event.is_none_or(|last| event.at > last)
        {
            if let Some(turn) = self.turn.as_mut().filter(|turn| turn.is_working()) {
                turn.only_background = Some(false);
            } else {
                let phase = Phase::Working(WorkingReason::Call);
                self.turn = Some(Turn::moved(self.turn.as_ref(), phase, event.at));
            }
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
                self.turn.as_ref().map(|turn| match turn.phase {
                    Phase::Working(reason) => Condition::Working(reason),
                    Phase::YourTurn(reason) => Condition::YourTurn(reason),
                })
            })
    }

    /// Computes the derived state after an event stamped `at` and says whether it changed.
    fn derive(&mut self, at: Timestamp) -> bool {
        let turn_started_at = self.turn.as_ref().and_then(|turn| turn.started_at);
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
#[derive(Debug, Clone)]
struct Turn {
    phase: Phase,
    started_at: Option<Timestamp>,
    /// The end of the last message, once the turn has finished.
    excerpt: Option<Passage>,
    /// Whether only background tasks go on. `None` for a working turn that was restored: the
    /// stored reason is the one the work began with.
    only_background: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
enum Phase {
    Working(WorkingReason),
    YourTurn(YourTurnReason),
}

impl Phase {
    const fn is_finished(self) -> bool {
        matches!(self, Self::YourTurn(YourTurnReason::Finished))
    }
}

impl Turn {
    /// The turn in its next phase, without an excerpt.
    fn moved(previous: Option<&Self>, phase: Phase, at: Timestamp) -> Self {
        let starts = matches!(phase, Phase::Working(_)) && !previous.is_some_and(Self::is_working);
        Self {
            phase,
            started_at: if starts {
                Some(at)
            } else {
                previous.and_then(|turn| turn.started_at)
            },
            excerpt: None,
            only_background: Some(matches!(phase, Phase::Working(WorkingReason::Background))),
        }
    }

    const fn is_working(&self) -> bool {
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
    /// The earliest stamp of what opened it; the item has its own, which may be later.
    opened_at: Timestamp,
    /// `None` when it was restored: nothing is known of what it asks.
    item: Option<MirroredItem>,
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
                None => self.is_closed_by_any(kind, thread, event),
                Some(own) => own == thread && self.is_closed_by_own(kind, thread, event),
            }
    }

    /// Whether an event closes the dialog when it is not known whose the dialog is.
    fn is_closed_by_any(&self, kind: HookEvent, thread: &Thread, event: &SessionEvent) -> bool {
        match self.kind {
            // Text typed at an open question answers it, so the question counts as open until its
            // own end is reported or the main thread goes on, which subagents do beside it.
            DialogKind::Question => match kind {
                HookEvent::PostToolUse | HookEvent::PostToolUseFailure => {
                    DialogKind::of_tool(event) == Some(self.kind)
                }
                HookEvent::PreToolUse | HookEvent::Stop | HookEvent::StopFailure => {
                    *thread == Thread::Main
                }
                _ => false,
            },
            // A prompt typed at an open dialog is queued, so it says nothing of the dialog. Nor
            // does a batch: whether it had the dialog's call cannot be known, and any subagent's
            // batch can end while the dialog is open.
            DialogKind::Plan | DialogKind::Permission => !matches!(
                kind,
                HookEvent::Notification | HookEvent::UserPromptSubmit | HookEvent::PostToolBatch
            ),
        }
    }

    /// Whether an event of the dialog's own thread closes it.
    fn is_closed_by_own(&self, kind: HookEvent, thread: &Thread, event: &SessionEvent) -> bool {
        // Only a batch tells of a call that was refused or failed, and its report can be lost, so
        // the end of the turn closes the dialog too.
        thread.ends_turn_with(kind)
            || (kind == HookEvent::PostToolBatch
                && self
                    .item
                    .as_ref()
                    .is_some_and(|item| item.is_over_with_batch(event)))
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
