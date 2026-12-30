//! What the request for a window for a running session did, as the page is told it.

use board_desktop::placement::{FallbackReason, Opened, OutputFallback, Placed};
use serde::Serialize;

use super::{ON_A_LIT_MONITOR, fallback_notice, joined, left_elsewhere};

const STILL_OPEN: &str =
    "A window the board opened for this session is still open on the desktop; no other was opened";

/// A request for a window that did not fail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WindowOutcome {
    outcome: OutcomeKind,
    /// `None` when the placement does not know where the window is.
    #[serde(flatten)]
    place: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fallback: Option<Fallback>,
    /// All of it in a sentence for the user.
    says: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum OutcomeKind {
    Opened,
    /// The window is a waiting window, as every monitor is powered off.
    Waiting,
    /// One the board opened before is still open, so none was opened.
    AlreadyOpen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    output: String,
    workspace: String,
    new_workspace: bool,
}

/// Why the window is not on the session output, and which output has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Fallback {
    configured: String,
    reason: Reason,
    used: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    used_identity: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Reason {
    NotConnected,
    PoweredOff,
}

impl WindowOutcome {
    /// That of a request made while a window the board opened for the session is open.
    pub fn already_open() -> Self {
        Self {
            outcome: OutcomeKind::AlreadyOpen,
            place: None,
            fallback: None,
            says: STILL_OPEN.to_owned(),
        }
    }

    /// That of a window whose terminal is attached but which the placement did not find, for the
    /// reason `why`.
    pub fn opened_somewhere(why: &str) -> Self {
        Self {
            outcome: OutcomeKind::Opened,
            place: None,
            fallback: None,
            says: format!(
                "A window opened on the desktop, but the board could not tell where: {why}"
            ),
        }
    }

    /// Whether the request opened a window.
    pub const fn opened_one(&self) -> bool {
        !matches!(self.outcome, OutcomeKind::AlreadyOpen)
    }
}

impl From<Opened> for WindowOutcome {
    fn from(opened: Opened) -> Self {
        let says = sentence(&opened);
        let (outcome, place) = match opened.placed {
            Placed::OnNewWorkspace { output, workspace } => (
                OutcomeKind::Opened,
                Some(Place {
                    output,
                    workspace,
                    new_workspace: true,
                }),
            ),
            Placed::Elsewhere { output, workspace } => (
                OutcomeKind::Opened,
                Some(Place {
                    output,
                    workspace,
                    new_workspace: false,
                }),
            ),
            Placed::Unplaced => (OutcomeKind::Opened, None),
            Placed::Waiting => (OutcomeKind::Waiting, None),
        };
        Self {
            outcome,
            place,
            fallback: opened.fallback.map(Fallback::from),
            says,
        }
    }
}

impl From<OutputFallback> for Fallback {
    fn from(fallback: OutputFallback) -> Self {
        Self {
            configured: fallback.configured,
            reason: match fallback.reason {
                FallbackReason::NotConnected => Reason::NotConnected,
                FallbackReason::PoweredOff => Reason::PoweredOff,
            },
            used: fallback.used,
            used_identity: fallback.used_identity,
        }
    }
}

/// Where the window opened, after why it is not on the session output if it is not.
fn sentence(opened: &Opened) -> String {
    let fallback = opened
        .fallback
        .as_ref()
        .map(|fallback| fallback_notice("The window", fallback));
    let placed = match &opened.placed {
        Placed::OnNewWorkspace { output, workspace } => {
            format!("A window opened on workspace {workspace} of {output}")
        }
        Placed::Elsewhere { output, workspace } => left_elsewhere("A window", output, workspace),
        Placed::Unplaced => "A window opened on the desktop".to_owned(),
        Placed::Waiting => format!(
            "A window opened, but the monitors are powered off, so it has no workspace of its own; \
             {ON_A_LIT_MONITOR}"
        ),
    };
    joined(fallback, placed)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const IDENTITY: &str = "Maker Model 0001";

    fn answered(placed: Placed, fallback: Option<OutputFallback>) -> Value {
        serde_json::to_value(WindowOutcome::from(Opened { placed, fallback })).unwrap()
    }

    fn fallback(reason: FallbackReason, used_identity: Option<&str>) -> OutputFallback {
        OutputFallback {
            configured: "DP-9".to_owned(),
            reason,
            used: "DP-3".to_owned(),
            used_identity: used_identity.map(str::to_owned),
        }
    }

    fn on_new_workspace() -> Placed {
        Placed::OnNewWorkspace {
            output: "DP-3".to_owned(),
            workspace: "7".to_owned(),
        }
    }

    #[test]
    fn a_window_says_where_it_opened() {
        let table = [
            (
                on_new_workspace(),
                json!({
                    "outcome": "opened",
                    "output": "DP-3",
                    "workspace": "7",
                    "newWorkspace": true,
                    "says": "A window opened on workspace 7 of DP-3",
                }),
            ),
            (
                Placed::Elsewhere {
                    output: "DP-3".to_owned(),
                    workspace: "2".to_owned(),
                },
                json!({
                    "outcome": "opened",
                    "output": "DP-3",
                    "workspace": "2",
                    "newWorkspace": false,
                    "says": "A window opened on workspace 2 of DP-3, not on a new workspace; it \
                             was left there",
                }),
            ),
            (
                Placed::Unplaced,
                json!({"outcome": "opened", "says": "A window opened on the desktop"}),
            ),
            (
                Placed::Waiting,
                json!({
                    "outcome": "waiting",
                    "says": "A window opened, but the monitors are powered off, so it has no \
                             workspace of its own; it will appear on the workspace a monitor shows \
                             when the monitors come on",
                }),
            ),
        ];

        for (placed, answer) in table {
            assert_eq!(answered(placed, None), answer);
        }
    }

    #[test]
    fn a_fallback_from_the_session_output_is_said_first() {
        assert_eq!(
            answered(
                on_new_workspace(),
                Some(fallback(FallbackReason::NotConnected, Some(IDENTITY)))
            ),
            json!({
                "outcome": "opened",
                "output": "DP-3",
                "workspace": "7",
                "newWorkspace": true,
                "fallback": {
                    "configured": "DP-9",
                    "reason": "notConnected",
                    "used": "DP-3",
                    "usedIdentity": IDENTITY,
                },
                "says": "The window opened on DP-3 (Maker Model 0001), because the session output \
                         DP-9 is not connected; A window opened on workspace 7 of DP-3",
            })
        );
        assert_eq!(
            answered(
                Placed::Unplaced,
                Some(fallback(FallbackReason::PoweredOff, None))
            ),
            json!({
                "outcome": "opened",
                "fallback": {
                    "configured": "DP-9",
                    "reason": "poweredOff",
                    "used": "DP-3",
                },
                "says": "The window opened on DP-3, because the session output DP-9 is powered \
                         off; A window opened on the desktop",
            })
        );
    }

    #[test]
    fn a_window_that_is_still_open_is_told_from_one_that_was_opened() {
        let still_open = WindowOutcome::already_open();

        assert!(!still_open.opened_one());
        assert_eq!(
            serde_json::to_value(still_open).unwrap(),
            json!({
                "outcome": "alreadyOpen",
                "says": "A window the board opened for this session is still open on the desktop; \
                         no other was opened",
            })
        );
        for placed in [on_new_workspace(), Placed::Unplaced, Placed::Waiting] {
            assert!(WindowOutcome::from(Opened::from(placed)).opened_one());
        }
    }
}
