//! What a deployment is: a pull request or workflow run a deploy hub takes to production, its state
//! and its workflow runs. The deployments themselves are the entries of the
//! [`deploy_queue`](crate::deploy_queue).
//!
//! They were items of kind `deploy` on the sessions' boards before there was a queue. Boards may
//! still hold such rows, which are read once to carry them over and never written. A row may hold
//! any text as its state.

use std::borrow::Borrow;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;

use crate::board::{Board, Fields, Item};
use crate::pull_request::PullRequest;
use crate::workflow_run::WorkflowRun;

/// The state of a deployment the user requested and no session has taken up. Only the server sets
/// it, so it is no [`RowState`].
pub const REQUESTED: &str = "requested";

/// Why a session's write of an item that shows a deployment is refused.
pub const ITEM_WRITE_REFUSAL: &str = "an item of kind deploy is a row of the deployments view, \
    which only `agent-board deployment` writes; see `agent-board deployment --help`";

/// A word that is no state a session can write.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("'{word}' is not a {what}; use one of: {allowed}")]
pub struct UnknownState {
    word: String,
    what: &'static str,
    allowed: String,
}

/// Defines a state by the words it is stored as.
macro_rules! state {
    ($(#[$meta:meta])* $name:ident, $what:literal, { $($variant:ident => $word:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }

            /// Every word there is for it, separated by commas.
            #[must_use]
            pub fn words() -> String {
                [$($word,)+].join(", ")
            }

            fn stored(word: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|state| state.as_str() == word)
            }
        }

        impl FromStr for $name {
            type Err = UnknownState;

            fn from_str(word: &str) -> Result<Self, UnknownState> {
                Self::stored(word).ok_or_else(|| UnknownState {
                    word: word.to_owned(),
                    what: $what,
                    allowed: Self::words(),
                })
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer)?
                    .parse()
                    .map_err(de::Error::custom)
            }
        }
    };
}

state! {
    /// How far a deployment is, as a session says it.
    RowState, "deployment state", {
        Queued => "queued",
        Merging => "merging",
        Deploying => "deploying",
        NeedsYou => "needs_you",
        Succeeded => "succeeded",
        Failed => "failed",
        Cancelled => "cancelled",
    }
}

state! {
    /// How far one workflow run of a deployment is.
    RunState, "run state", {
        Queued => "queued",
        Running => "running",
        WaitingApproval => "waiting_approval",
        Succeeded => "succeeded",
        Failed => "failed",
        Cancelled => "cancelled",
    }
}

impl RowState {
    /// The `status` of a deployment in this state. A failed one stays open: somebody has to act on
    /// it.
    #[must_use]
    pub const fn status(self) -> &'static str {
        match self {
            Self::Succeeded => "done",
            Self::Cancelled => "dropped",
            Self::Queued | Self::Merging | Self::Deploying | Self::NeedsYou | Self::Failed => {
                "open"
            }
        }
    }
}

impl RunState {
    #[must_use]
    pub const fn has_ended(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeploymentError {
    #[error(
        "expected the URL of a GitHub pull request (https://github.com/<owner>/<repo>/pull/<number>) or of a workflow run (https://github.com/<owner>/<repo>/actions/runs/<run id>)"
    )]
    NotDeployable,
    #[error(
        "expected the URL of a workflow run (https://github.com/<owner>/<repo>/actions/runs/<run id>)"
    )]
    NotARun,
    #[error("{0} is already used for another address on this board")]
    IdTaken(String),
    #[error("no deployment {0} on this board")]
    NoSuchRow(String),
}

/// What a deployment is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    PullRequest(PullRequest),
    WorkflowRun(WorkflowRun),
}

impl Address {
    #[must_use]
    pub fn from_url(url: &str) -> Option<Self> {
        PullRequest::from_url(url)
            .map(Self::PullRequest)
            .or_else(|| WorkflowRun::from_url(url).map(Self::WorkflowRun))
    }

    /// The id the deployment had as a row on a board, which an entry carried over from one keeps.
    #[must_use]
    pub fn row_id(&self) -> String {
        match self {
            Self::PullRequest(pull) => format!("deploy-{}-{}", pull.repository(), pull.number()),
            Self::WorkflowRun(run) => format!("deploy-{}-run-{}", run.repository(), run.id()),
        }
    }

    /// The id of the deployment in the deploy queue, which tells apart repositories of the same
    /// name.
    #[must_use]
    pub fn entry_id(&self) -> String {
        let (owner, repository) = (self.owner(), self.repository());
        match self {
            Self::PullRequest(pull) => format!("deploy-{owner}-{repository}-{}", pull.number()),
            Self::WorkflowRun(run) => format!("deploy-{owner}-{repository}-run-{}", run.id()),
        }
    }

    pub(crate) fn owner(&self) -> &str {
        match self {
            Self::PullRequest(pull) => pull.owner(),
            Self::WorkflowRun(run) => run.owner(),
        }
    }

    pub(crate) fn repository(&self) -> &str {
        match self {
            Self::PullRequest(pull) => pull.repository(),
            Self::WorkflowRun(run) => run.repository(),
        }
    }

    pub(crate) fn number(&self) -> Option<u64> {
        match self {
            Self::PullRequest(pull) => Some(pull.number()),
            Self::WorkflowRun(_) => None,
        }
    }

    pub(crate) fn title(&self) -> String {
        match self {
            Self::PullRequest(pull) => format!("{}#{}", pull.repository(), pull.number()),
            Self::WorkflowRun(run) => format!("{} run {}", run.repository(), run.id()),
        }
    }

    /// The URL in its normal form.
    pub(crate) fn url(&self) -> String {
        match self {
            Self::PullRequest(pull) => pull.url(),
            Self::WorkflowRun(run) => run.url(),
        }
    }
}

/// What a session says of one workflow run of a deployment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunReport<'a> {
    pub url: &'a str,
    pub state: RunState,
    /// What the run is called. A run that is there already keeps its label without one.
    pub label: Option<&'a str>,
    /// Where in the run it is. Without one the run has none.
    pub stage: Option<&'a str>,
}

/// Adds the reported run to `runs`, or updates the one of the same address. An empty label or stage
/// counts as none.
///
/// # Errors
///
/// Returns [`DeploymentError::NotARun`] when the report's `url` is not that of a workflow run.
pub(crate) fn report_run(
    runs: &mut Vec<Value>,
    report: &RunReport<'_>,
) -> Result<(), DeploymentError> {
    let address = WorkflowRun::from_url(report.url).ok_or(DeploymentError::NotARun)?;
    let known = runs
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .find(|run| {
            run.get("url")
                .and_then(Value::as_str)
                .and_then(WorkflowRun::from_url)
                .as_ref()
                == Some(&address)
        });
    if let Some(run) = known {
        report.write_to(run);
    } else {
        let mut run = Fields::new();
        run.insert("url".to_owned(), address.url().into());
        report.write_to(&mut run);
        runs.push(Value::Object(run));
    }
    Ok(())
}

impl RunReport<'_> {
    fn write_to(&self, run: &mut Fields) {
        if let Some(label) = self.label.filter(|label| !label.is_empty()) {
            run.insert("label".to_owned(), label.into());
        }
        run.insert("state".to_owned(), self.state.as_str().into());
        match self.stage.filter(|stage| !stage.is_empty()) {
            Some(stage) => {
                run.insert("stage".to_owned(), stage.into());
            }
            None => {
                run.shift_remove("stage");
            }
        }
    }
}

/// A deployment reduced to what a list of them tells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowSummary<'a> {
    pub id: &'a str,
    pub state: &'a str,
    pub finished: bool,
    pub ended_runs: usize,
    pub runs: usize,
    pub title: String,
    pub note: &'a str,
}

/// What someone who waits for a pull request is told of its deployment, and nothing else of the
/// queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitedRow {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deploy_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub runs: Vec<RunAddress>,
}

/// A workflow run of a [`WaitedRow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunAddress {
    pub url: String,
}

/// A row and where it is.
pub(crate) struct FoundRow<'a> {
    pub sid: &'a str,
    pub board: &'a Board,
    pub id: &'a str,
    pub row: Item<&'a Fields>,
}

/// The rows of all boards.
pub(crate) fn all_rows(boards: &[(String, Board)]) -> impl Iterator<Item = FoundRow<'_>> {
    boards.iter().flat_map(|(sid, board)| {
        board
            .items()
            .filter(|(_, item)| item.is_former_deployment())
            .map(move |(id, row)| FoundRow {
                sid,
                board,
                id,
                row,
            })
    })
}

/// The row of the address that was written last. Rows written before writes were numbered are
/// ordered by their time.
///
/// Rows are matched by address and not by id, so that an address in other letters finds them.
pub(crate) fn newest_row_of<'a>(
    boards: &'a [(String, Board)],
    address: &Address,
) -> Option<FoundRow<'a>> {
    all_rows(boards)
        .filter(|found| found.row.url().and_then(Address::from_url).as_ref() == Some(address))
        .max_by(|one, other| {
            (one.row.seq(), one.row.updated_at(), one.sid).cmp(&(
                other.row.seq(),
                other.row.updated_at(),
                other.sid,
            ))
        })
}

pub(crate) fn run_addresses(runs: &[Value]) -> Vec<RunAddress> {
    runs.iter()
        .filter_map(|run| run.get("url")?.as_str())
        .map(|url| RunAddress {
            url: url.to_owned(),
        })
        .collect()
}

/// Whether nothing is left to do for the row. An item write could close a row without a word on its
/// state, or the other way round, so either tells.
pub(crate) fn is_finished<F: Borrow<Fields>>(row: &Item<F>) -> bool {
    !row.is_open()
        || row
            .deploy_state()
            .and_then(RowState::stored)
            .is_some_and(|state| state.status() != "open")
}

pub(crate) fn stored_runs<F: Borrow<Fields>>(row: &Item<F>) -> &[Value] {
    row.get("runs")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub(crate) fn has_ended(run: &Value) -> bool {
    run_state(run).is_some_and(RunState::has_ended)
}

/// The state of a stored run, if it is one a session can write.
pub(crate) fn run_state(run: &Value) -> Option<RunState> {
    run.get("state")
        .and_then(Value::as_str)
        .and_then(RunState::stored)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_state_is_read_and_written_as_its_word() {
        let rows = [
            "queued",
            "merging",
            "deploying",
            "needs_you",
            "succeeded",
            "failed",
            "cancelled",
        ];
        assert_eq!(json!(RowState::ALL), json!(rows));
        for word in rows {
            assert_eq!(word.parse::<RowState>().map(RowState::as_str), Ok(word));
        }

        let runs = [
            "queued",
            "running",
            "waiting_approval",
            "succeeded",
            "failed",
            "cancelled",
        ];
        assert_eq!(json!(RunState::ALL), json!(runs));
        for word in runs {
            assert_eq!(word.parse::<RunState>().map(RunState::as_str), Ok(word));
        }

        let read: Vec<RunState> = serde_json::from_value(json!(runs)).expect("known words");
        assert_eq!(read, RunState::ALL);
        assert!(serde_json::from_value::<RunState>(json!("waiting-approval")).is_err());
    }

    #[test]
    fn any_other_word_is_refused_with_those_there_are() {
        let row = |word: &str| word.parse::<RowState>().expect_err("refused").to_string();
        assert_eq!(
            row("needs-you"),
            "'needs-you' is not a deployment state; use one of: queued, merging, deploying, needs_you, succeeded, failed, cancelled"
        );
        assert!(row("requested").starts_with("'requested' is not a deployment state; "));
        assert_eq!(
            "waiting-approval"
                .parse::<RunState>()
                .expect_err("refused")
                .to_string(),
            "'waiting-approval' is not a run state; use one of: queued, running, waiting_approval, succeeded, failed, cancelled"
        );
    }

    #[test]
    fn the_status_follows_the_state() {
        for (state, status) in [
            (RowState::Queued, "open"),
            (RowState::Merging, "open"),
            (RowState::Deploying, "open"),
            (RowState::NeedsYou, "open"),
            (RowState::Succeeded, "done"),
            (RowState::Failed, "open"),
            (RowState::Cancelled, "dropped"),
        ] {
            assert_eq!(state.status(), status, "{state}");
        }
    }

    #[test]
    fn a_deployment_is_named_after_its_address() {
        let named = |url: &str| {
            Address::from_url(url).map(|address| (address.title(), address.url(), address.number()))
        };
        let pull = "https://github.com/example-org/shop/pull/42";
        let run = "https://github.com/example-org/shop/actions/runs/9001";
        assert_eq!(
            named(&format!("{pull}/files")),
            Some(("shop#42".to_owned(), pull.to_owned(), Some(42)))
        );
        assert_eq!(
            named(run),
            Some(("shop run 9001".to_owned(), run.to_owned(), None))
        );
        for url in [
            "",
            "shop#42",
            "https://github.com/example-org/shop/issues/42",
        ] {
            assert_eq!(named(url), None);
        }
        assert_eq!(
            DeploymentError::NotDeployable.to_string(),
            "expected the URL of a GitHub pull request (https://github.com/<owner>/<repo>/pull/<number>) or of a workflow run (https://github.com/<owner>/<repo>/actions/runs/<run id>)"
        );
    }
}
