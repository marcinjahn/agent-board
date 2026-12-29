//! Mirrored items: what the board shows for a dialog that is open in a session's terminal. The
//! session neither writes nor closes them, and they are never stored.

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::derived_state::DialogKind;
use crate::dialog::{Answer, Question};
use crate::session_event::{BatchCall, HookEvent, Line, SessionEvent};
use crate::time;

/// How long an item stays readable after its end.
const READABLE_AFTER_END: SignedDuration = SignedDuration::from_secs(60);

/// The reason of an interrupt that is the user's refusal in the dialog itself.
const PERMISSION_DENIED: &str = "permission_denied";

/// The item of one dialog, as the payload has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirroredItem {
    /// Never changes, and holds a colon, which no id given by a session can.
    pub id: String,
    /// Tells apart, and orders, the items a session opened in the same millisecond.
    #[serde(skip)]
    number: u64,
    pub kind: DialogKind,
    #[serde(with = "time::millis")]
    pub opened_at: Timestamp,
    /// Whether a subagent's call raised the dialog.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub subagent: bool,
    /// The call a question or a plan is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// The tool a permission prompt is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// What the call a permission prompt is about is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<Line>,
    /// `None` while the dialog is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<Ended>,
}

/// The end of a mirrored item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ended {
    pub how: Ending,
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<Answer>,
}

/// How a dialog ended, as far as the session's events say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// The questions were answered.
    Answered,
    /// The plan was approved.
    Approved,
    /// The questions were dismissed.
    Dismissed,
    /// The plan was rejected.
    Rejected,
    /// The permission was denied or its prompt dismissed; the events do not tell which.
    DeniedOrDismissed,
    /// The dialog is gone and nothing says how.
    Closed,
}

impl Ending {
    /// How a dialog of `kind` ends when the user refuses what it asks.
    const fn of_refused(kind: DialogKind) -> Self {
        match kind {
            DialogKind::Question => Self::Dismissed,
            DialogKind::Plan => Self::Rejected,
            DialogKind::Permission => Self::DeniedOrDismissed,
        }
    }
}

impl MirroredItem {
    /// The item of the dialog of `kind` that `event` opens, the session's item number `number`.
    pub(crate) fn opened_by(event: &SessionEvent, kind: DialogKind, number: u64) -> Self {
        let mut item = Self {
            id: format!("dialog:{}-{number}", event.at.as_millisecond()),
            number,
            kind,
            opened_at: event.at,
            subagent: event.agent_id.is_some(),
            call_id: None,
            questions: Vec::new(),
            tool: None,
            description: None,
            ended: None,
        };
        if kind == DialogKind::Permission {
            item.tool.clone_from(&event.tool);
            item.description.clone_from(&event.description);
        } else {
            item.fill_in(event);
        }
        item
    }

    /// Takes from another event of the same question or plan what is not known yet. Nothing ties
    /// two permission requests together, so a prompt has only what its own event said.
    pub(crate) fn fill_in(&mut self, event: &SessionEvent) {
        if self.kind == DialogKind::Permission || self.is_of_another_call(event) {
            return;
        }
        if self.call_id.is_none() {
            self.call_id.clone_from(&event.call_id);
        }
        if self.questions.is_empty() {
            self.questions.clone_from(&event.questions);
        }
    }

    /// Whether `event`, which opens a dialog of the same thread and kind, opens a later one than
    /// this item's.
    pub(crate) fn gives_way_to(&self, event: &SessionEvent) -> bool {
        event.at > self.opened_at
            && (self.kind == DialogKind::Permission || self.is_of_another_call(event))
    }

    fn is_of_another_call(&self, event: &SessionEvent) -> bool {
        is_another_call(self.call_id.as_deref(), event)
    }

    /// The call of a finished batch that had this item's dialog. A question or a plan has the id of
    /// its call. A prompt names no call, but those of a batch open one after another, so the last
    /// call of its tool is the best guess. When that one needed no prompt, a refusal of the prompt's
    /// own call is missed.
    fn call_in<'a>(&self, batch: &'a [BatchCall]) -> Option<&'a BatchCall> {
        match self.kind {
            DialogKind::Question | DialogKind::Plan => {
                let own = self.call_id.as_deref()?;
                batch.iter().find(|call| call.call_id() == Some(own))
            }
            DialogKind::Permission => {
                let tool = self.tool.as_deref()?;
                batch.iter().rfind(|call| call.tool() == tool)
            }
        }
    }

    /// Whether the batch that `event` reports had this item's dialog, which is then over.
    pub(crate) fn is_over_with_batch(&self, event: &SessionEvent) -> bool {
        event.at > self.opened_at && self.call_in(&event.batch).is_some()
    }

    /// How `event`, which closes the item's dialog, ends the item.
    fn ending(&self, event: &SessionEvent) -> Ending {
        // An answer or a refusal that is not later than the item was given to an earlier dialog.
        if event.at <= self.opened_at {
            return Ending::Closed;
        }
        match (event.kind(), self.kind) {
            (Some(HookEvent::PostToolUse), _) if self.is_of_another_call(event) => Ending::Closed,
            (Some(HookEvent::PostToolUse), DialogKind::Question) => Ending::Answered,
            (Some(HookEvent::PostToolUse), DialogKind::Plan) => Ending::Approved,
            (Some(HookEvent::Interrupt), kind) if is_refusal(event) => Ending::of_refused(kind),
            (Some(HookEvent::PostToolBatch), kind)
                if self
                    .call_in(&event.batch)
                    .is_some_and(BatchCall::is_refused) =>
            {
                Ending::of_refused(kind)
            }
            _ => Ending::Closed,
        }
    }

    /// The item after `event` closed its dialog.
    pub(crate) fn ended_by(self, event: &SessionEvent) -> Self {
        let how = self.ending(event);
        self.ended(
            how,
            event,
            if how == Ending::Answered {
                event.answers.clone()
            } else {
                Vec::new()
            },
        )
    }

    /// Takes from `event` how the item ended, when it ended before without a word of that. The
    /// events of one call may arrive in any order, and only some of them say it.
    pub(crate) fn correct_ending(&mut self, event: &SessionEvent) {
        let is_unexplained = self
            .ended
            .as_ref()
            .is_some_and(|ended| ended.how == Ending::Closed);
        if is_unexplained && self.is_told_of_by(event) && self.ending(event) != Ending::Closed {
            *self = self.clone().ended_by(event);
        }
    }

    /// Whether `event` names the very call that is this question or plan.
    fn is_told_of_by(&self, event: &SessionEvent) -> bool {
        self.call_id.is_some()
            && (event.call_id == self.call_id || self.call_in(&event.batch).is_some())
    }

    /// The item after `event` opened another dialog in its place.
    pub(crate) fn replaced_by(self, event: &SessionEvent) -> Self {
        self.ended(Ending::Closed, event, Vec::new())
    }

    fn ended(self, how: Ending, event: &SessionEvent, answers: Vec<Answer>) -> Self {
        Self {
            ended: Some(Ended {
                how,
                at: event.at.max(self.opened_at),
                answers,
            }),
            ..self
        }
    }

    /// Whether the item is open, or ended so shortly before `at` that it is still to be shown.
    pub(crate) fn is_readable_at(&self, at: Timestamp) -> bool {
        self.ended
            .as_ref()
            .is_none_or(|ended| at.duration_since(ended.at) < READABLE_AFTER_END)
    }

    /// Sorts items by when they were opened, the same way at every call.
    pub(crate) const fn opening_order(&self) -> (Timestamp, u64) {
        (self.opened_at, self.number)
    }
}

/// Whether `event` is of another call than `own`: both ids are known and differ.
pub(crate) fn is_another_call(own: Option<&str>, event: &SessionEvent) -> bool {
    own.zip(event.call_id.as_deref())
        .is_some_and(|(own, other)| own != other)
}

/// Whether an interrupt refused what a dialog asked, rather than stopping a call that runs. One
/// without a reason counts as a refusal.
fn is_refusal(interrupt: &SessionEvent) -> bool {
    interrupt
        .reason
        .as_deref()
        .is_none_or(|reason| reason == PERMISSION_DENIED)
}
