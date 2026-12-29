//! What a dialog is known by from its opening alone, and the strict rule for its end.

use jiff::Timestamp;

use super::{DialogKind, Thread, ends_every_dialog};
use crate::mirrored_item::is_another_call;
use crate::session_event::{HookEvent, SessionEvent};

/// The opening of a dialog: whose it is and what its call is known by, without any text of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Opening {
    /// `None` when it was restored from a stored state that does not say whose it is.
    pub thread: Option<Thread>,
    pub kind: DialogKind,
    /// The earliest stamp of what opened it.
    pub opened_at: Timestamp,
    /// The call a question or a plan is.
    pub call_id: Option<String>,
    /// The tool a permission is about.
    pub tool: Option<String>,
}

impl Opening {
    pub fn by(event: &SessionEvent, thread: Thread, kind: DialogKind) -> Self {
        let is_permission = kind == DialogKind::Permission;
        Self {
            thread: Some(thread),
            kind,
            opened_at: event.at,
            call_id: event.call_id.clone().filter(|_| !is_permission),
            tool: event.tool.clone().filter(|_| is_permission),
        }
    }

    pub const fn of_unknown_thread(kind: DialogKind, opened_at: Timestamp) -> Self {
        Self {
            thread: None,
            kind,
            opened_at,
            call_id: None,
            tool: None,
        }
    }

    pub fn is_of(&self, thread: &Thread, kind: DialogKind) -> bool {
        self.thread.as_ref() == Some(thread) && self.kind == kind
    }

    /// Whether `event`, which opens a dialog of the same thread and kind, belongs to this one
    /// rather than to one beside it. That another dialog opens does not tell that this one is over.
    pub fn takes_in(&self, event: &SessionEvent) -> bool {
        if self.kind == DialogKind::Permission {
            // Nothing ties two permission requests together but that they are one and the same.
            event.at == self.opened_at && event.tool == self.tool
        } else {
            !is_another_call(self.call_id.as_deref(), event)
        }
    }

    /// Takes in another opening of the same dialog.
    pub fn merge(&mut self, again: Self) {
        self.opened_at = self.opened_at.min(again.opened_at);
        self.call_id = self.call_id.take().or(again.call_id);
    }

    /// Whether `event`, one of `thread`, proves that the dialog is over. Its own end may have come
    /// while no server listened, or be told by no event, so what follows it has to tell.
    pub fn is_proven_over_by(
        &self,
        kind: HookEvent,
        thread: &Thread,
        event: &SessionEvent,
    ) -> bool {
        if event.at <= self.opened_at {
            return false;
        }
        ends_every_dialog(kind, event)
            || match &self.thread {
                None => self.is_over_with_any(kind, thread, event),
                Some(own) if own == thread => self.is_over_with_own(kind, thread, event),
                // Its subagent is gone, and may have ended while no server listened.
                Some(own) => {
                    *own != Thread::Main
                        && *thread == Thread::Main
                        && kind == HookEvent::Stop
                        && event.background_running == Some(false)
                }
            }
    }

    /// Whether an event ends the dialog when it is not known whose the dialog is.
    fn is_over_with_any(&self, kind: HookEvent, thread: &Thread, event: &SessionEvent) -> bool {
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

    /// Whether an event of the dialog's own thread proves that it is over. A thread runs one batch
    /// of calls at a time, and a batch ends only once every dialog of its calls is over: one that
    /// ended after the dialog opened was the dialog's own or a later one. The start or the end of a
    /// single call proves nothing, since the calls of a batch run side by side.
    fn is_over_with_own(&self, kind: HookEvent, thread: &Thread, event: &SessionEvent) -> bool {
        thread.ends_turn_with(kind)
            || match kind {
                // One that names no call could not be read.
                HookEvent::PostToolBatch => !event.batch.is_empty(),
                HookEvent::PostToolUse => {
                    DialogKind::of_tool(event) == Some(self.kind)
                        && !is_another_call(self.call_id.as_deref(), event)
                }
                _ => false,
            }
    }
}
