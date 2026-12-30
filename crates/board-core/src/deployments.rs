//! The rows of the `deployments` view: items of kind `deploy`, one for every pull request or
//! workflow run a deploy hub takes to production.
//!
//! A row is written by the operations here or, for a request of the user, by
//! [`deploy`](crate::deploy), and never by a write of its item: see [`ITEM_WRITE_REFUSAL`]. Both
//! store the same fields: `repo`, `number` (a pull request's only), `title`, `url`, `deployState`,
//! `runs` (a list of `url`, `label`, `state`, `stage`), `note` and `order` beside those of every
//! item. A board file may hold any text as a state; it is kept and shown as it is.
//!
//! The caller holds the board-write lock, numbers the write with `Store::touch`, saves a changed
//! board and only then records the events. A board that did not change, or whose operation failed,
//! is not to be saved.

use std::borrow::Borrow;
use std::fmt;
use std::str::FromStr;

use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::board::{Board, Fields, Item, MalformedItem};
use crate::delivery::Applied;
use crate::item_write::{self, Write};
use crate::pull_request::PullRequest;
use crate::views::DEPLOYMENTS;
use crate::workflow_run::WorkflowRun;

/// The state of a row the user requested and no session has taken up. Only the server sets it, so
/// it is no [`RowState`].
pub const REQUESTED: &str = "requested";

/// Why a session's write of an item that is a row is refused.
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
    /// The `status` of a row in this state. A failed deployment stays open: somebody has to act on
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
    #[error(transparent)]
    Malformed(#[from] MalformedItem),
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

    /// The id of the deployment's row, the same on every board.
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
            Self::PullRequest(pull) => pull_request_title(pull.repository(), pull.number()),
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

pub(crate) fn pull_request_title(repository: &str, number: u64) -> String {
    format!("{repository}#{number}")
}

/// A row that is last on the board and has no state yet.
pub(crate) fn new_row(
    board: &Board,
    repository: &str,
    number: Option<u64>,
    title: &str,
    url: &str,
) -> Item {
    let mut row = Item::new(Fields::new());
    row.set("kind", DEPLOYMENTS.item_kind);
    row.set("repo", repository);
    if let Some(number) = number {
        row.set("number", number);
    }
    row.set("title", title);
    row.set("url", url);
    row.set("runs", Vec::<Value>::new());
    row.set("order", next_order(board));
    row
}

/// One more than the highest order of any item on the board, where numbers are the only orders
/// there are. Python's `int + 1` stays an integer and a float stays one, so does this.
fn next_order(board: &Board) -> Value {
    let highest = board
        .items()
        .filter_map(|(_, item)| item.get("order").and_then(Value::as_number).cloned())
        .map(|order| (order.as_f64().unwrap_or_default(), order))
        .reduce(|best, order| if order.0 > best.0 { order } else { best });
    let Some((float, number)) = highest else {
        return 1.into();
    };
    number
        .as_i64()
        .and_then(|order| order.checked_add(1))
        .map_or_else(|| (float + 1.0).into(), Value::from)
}

/// Adds a row in state `queued` for the pull request or workflow run at `url`, and returns its id.
/// A row that is there already is taken over if it was requested, starts a new round at the end of
/// the board if it is finished, and otherwise stays as it is. An empty `title` counts as none.
///
/// # Errors
///
/// Returns [`DeploymentError::NotDeployable`] for any other address, and
/// [`DeploymentError::IdTaken`] when the id belongs to something else on the board, such as a pull
/// request of the same number in a repository of the same name.
pub fn add(
    board: &mut Board,
    write: &Write<'_>,
    url: &str,
    title: Option<&str>,
) -> Result<Applied<String>, DeploymentError> {
    let address = Address::from_url(url).ok_or(DeploymentError::NotDeployable)?;
    let row_id = address.row_id();
    let title = title.filter(|title| !title.is_empty());
    let mut order = None;

    if let Some(row) = board.item(&row_id) {
        if !is_row_of(&row, &address) {
            return Err(DeploymentError::IdTaken(row_id));
        }
        if is_finished(&row) {
            order = Some(next_order(board));
        } else if row.deploy_state() != Some(REQUESTED) {
            return Ok(Applied::unchanged(row_id));
        }
    } else {
        let row = new_row(
            board,
            address.repository(),
            address.number(),
            &address.title(),
            &address.url(),
        );
        board.add_item(&row_id, row, write.at);
    }

    let events = item_write::write(board, write, &row_id, |row| {
        set_state(row, RowState::Queued);
        row.remove("note");
        if let Some(title) = title {
            row.set("title", title);
        }
        if let Some(order) = order {
            row.set("runs", Vec::<Value>::new());
            row.set("order", order);
        }
    })?;
    Ok(Applied {
        value: row_id,
        changed: true,
        events,
    })
}

/// Sets the state of a row, and its note if one is given: an empty one removes it.
///
/// # Errors
///
/// Returns [`DeploymentError::NoSuchRow`] when the board has no such row.
pub fn state(
    board: &mut Board,
    write: &Write<'_>,
    row_id: &str,
    state: RowState,
    note: Option<&str>,
) -> Result<Applied, DeploymentError> {
    change(board, write, row_id, |row| {
        set_state(row, state);
        if let Some(note) = note {
            set_note(row, note);
        }
    })
}

/// Sets the note of a row. An empty one removes it.
///
/// # Errors
///
/// Returns [`DeploymentError::NoSuchRow`] when the board has no such row.
pub fn note(
    board: &mut Board,
    write: &Write<'_>,
    row_id: &str,
    text: &str,
) -> Result<Applied, DeploymentError> {
    change(board, write, row_id, |row| set_note(row, text))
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

/// Adds a workflow run to a row, or updates the one of the same address. An empty label or stage
/// counts as none.
///
/// # Errors
///
/// Returns [`DeploymentError::NoSuchRow`] when the board has no such row, and
/// [`DeploymentError::NotARun`] when the report's `url` is not that of a workflow run.
pub fn run(
    board: &mut Board,
    write: &Write<'_>,
    row_id: &str,
    report: &RunReport<'_>,
) -> Result<Applied, DeploymentError> {
    let mut runs = stored_runs(&find_row(board, row_id)?).to_vec();
    report_run(&mut runs, report)?;
    change(board, write, row_id, |row| row.set("runs", runs))
}

/// Adds the reported run to `runs`, or updates the one of the same address.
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

/// A row reduced to what a list of the deployments tells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowSummary<'a> {
    pub id: &'a str,
    /// The state as it is stored, which may be a text that is no [`RowState`].
    pub state: &'a str,
    pub finished: bool,
    pub ended_runs: usize,
    pub runs: usize,
    pub title: &'a str,
    pub note: &'a str,
}

/// Every row of the board, finished ones too, in the order the page shows them in. A text a row
/// does not have is empty.
#[must_use]
pub fn rows(board: &Board) -> Vec<RowSummary<'_>> {
    let mut rows: Vec<(f64, RowSummary<'_>)> = board
        .items()
        .filter(|(_, item)| is_row(item))
        .map(|(id, item)| {
            let order = item.get("order").and_then(Value::as_f64).unwrap_or(0.0);
            (order, summary(id, item.into_fields()))
        })
        .collect();
    rows.sort_by(|(order, row), (other_order, other)| {
        order
            .total_cmp(other_order)
            .then_with(|| row.id.cmp(other.id))
    });
    rows.into_iter().map(|(_, row)| row).collect()
}

fn summary<'a>(id: &'a str, fields: &'a Fields) -> RowSummary<'a> {
    let text = |key: &str| fields.get(key).and_then(Value::as_str).unwrap_or_default();
    let row = Item::new(fields);
    let runs = stored_runs(&row);
    RowSummary {
        id,
        state: text("deployState"),
        finished: is_finished(&row),
        ended_runs: runs.iter().filter(|run| has_ended(run)).count(),
        runs: runs.len(),
        title: text("title"),
        note: text("note"),
    }
}

fn change(
    board: &mut Board,
    write: &Write<'_>,
    row_id: &str,
    change: impl FnOnce(&mut Item<&mut Fields>),
) -> Result<Applied, DeploymentError> {
    find_row(board, row_id)?;
    Ok(Applied {
        value: (),
        changed: true,
        events: item_write::write(board, write, row_id, change)?,
    })
}

fn find_row<'a>(board: &'a Board, row_id: &str) -> Result<Item<&'a Fields>, DeploymentError> {
    board
        .item(row_id)
        .filter(is_row)
        .ok_or_else(|| DeploymentError::NoSuchRow(row_id.to_owned()))
}

/// What someone who waits for a pull request is told of its row, and nothing else of the board
/// that holds it.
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

/// The row of the pull request that was written last among those of all boards, with the session
/// whose board holds it. Rows written before writes were numbered are ordered by their time.
///
/// Rows are matched by address and not by id, so that an address in other letters finds them.
#[must_use]
pub fn latest_row_of<'a>(
    boards: &'a [(String, Board)],
    pull: &PullRequest,
) -> Option<(&'a str, WaitedRow)> {
    newest_row_of(boards, &Address::PullRequest(pull.clone()))
        .map(|found| (found.sid, waited_row(&found.row)))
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
            .filter(|(_, item)| is_row(item))
            .map(move |(id, row)| FoundRow {
                sid,
                board,
                id,
                row,
            })
    })
}

/// The row of the address that was written last: see [`latest_row_of`].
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

fn waited_row<F: Borrow<Fields>>(row: &Item<F>) -> WaitedRow {
    let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
    WaitedRow {
        url: row.url().unwrap_or_default().to_owned(),
        deploy_state: text("deployState"),
        title: text("title"),
        note: text("note"),
        runs: run_addresses(stored_runs(row)),
    }
}

pub(crate) fn run_addresses(runs: &[Value]) -> Vec<RunAddress> {
    runs.iter()
        .filter_map(|run| run.get("url")?.as_str())
        .map(|url| RunAddress {
            url: url.to_owned(),
        })
        .collect()
}

fn is_row<F: Borrow<Fields>>(item: &Item<F>) -> bool {
    item.kind() == DEPLOYMENTS.item_kind
}

/// The pull request a row deploys: that of its address, if the row's id is the one of that
/// address. An item write can store any text as the address.
pub(crate) fn pull_request_of<F: Borrow<Fields>>(
    row_id: &str,
    row: &Item<F>,
) -> Option<PullRequest> {
    let address = Address::from_url(row.url()?)?;
    if !address.row_id().eq_ignore_ascii_case(row_id) {
        return None;
    }
    match address {
        Address::PullRequest(pull) => Some(pull),
        Address::WorkflowRun(_) => None,
    }
}

/// Whether the item is the row of the address. A row without an address is that of any.
pub(crate) fn is_row_of<F: Borrow<Fields>>(item: &Item<F>, address: &Address) -> bool {
    is_row(item)
        && item
            .url()
            .is_none_or(|url| Address::from_url(url).as_ref() == Some(address))
}

/// Whether nothing is left to do for the row. An item write may close a row without a word on its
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

fn set_state(row: &mut Item<&mut Fields>, state: RowState) {
    row.set_status(state.status());
    row.set("deployState", state.as_str());
}

fn set_note(row: &mut Item<&mut Fields>, text: &str) {
    if text.is_empty() {
        row.remove("note");
    } else {
        row.set("note", text);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const PULL: &str = "https://github.com/example-org/shop/pull/42";
    const ROW: &str = "deploy-shop-42";
    const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";
    const WRITE: Write<'_> = Write {
        sid: "hub",
        at: "2026-12-15T10:20:30Z",
        seq: 8,
    };

    fn board(items: &Value) -> Board {
        Board::from_value(json!({"session": {}, "items": items})).expect("a board")
    }

    fn with_row(row: &Value) -> Board {
        board(&json!({ROW: row}))
    }

    fn stored(board: &Board, id: &str) -> Value {
        Value::Object(board.item(id).expect("the row").fields().clone())
    }

    fn report(state: RunState) -> RunReport<'static> {
        RunReport {
            url: RUN,
            state,
            label: None,
            stage: None,
        }
    }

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
            let mut board = with_row(&json!({"kind": "deploy", "status": "open", "note": "n"}));
            let _ = super::state(&mut board, &WRITE, ROW, state, None).expect("written");
            let row = stored(&board, ROW);
            assert_eq!(row["status"], status, "{state}");
            assert_eq!(row["deployState"], state.as_str());
            assert_eq!(row["note"], "n");
            assert_eq!(row.get("resolvedAt").is_some(), status != "open", "{state}");
        }
    }

    #[test]
    fn a_new_row_is_queued_after_the_others() {
        let mut board = board(&json!({"a": {"kind": "note", "order": 4}}));

        let added = add(&mut board, &WRITE, &format!("{PULL}/files"), None).expect("added");

        assert_eq!((added.value.as_str(), added.changed), (ROW, true));
        assert_eq!(
            stored(&board, ROW),
            json!({
                "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42", "url": PULL,
                "runs": [], "order": 5, "status": "open", "deployState": "queued",
                "createdAt": WRITE.at, "updatedAt": WRITE.at, "seq": 8,
            })
        );
        assert_eq!(board.session().updated_at(), Some(WRITE.at));
    }

    #[test]
    fn a_workflow_run_can_be_deployed_too() {
        let mut board = board(&json!({}));

        let added = add(&mut board, &WRITE, RUN, None).expect("added");

        assert_eq!(added.value, "deploy-shop-run-9001");
        let row = stored(&board, "deploy-shop-run-9001");
        assert_eq!(row["title"], "shop run 9001");
        assert_eq!(row["url"], RUN);
        assert!(row.get("number").is_none());
    }

    #[test]
    fn a_given_title_is_kept() {
        let mut board = board(&json!({}));
        let _ = add(&mut board, &WRITE, PULL, Some("Faster search")).expect("added");
        assert_eq!(stored(&board, ROW)["title"], "Faster search");
    }

    #[test]
    fn any_other_address_is_refused_with_both_forms() {
        let mut board = board(&json!({}));
        for url in [
            "",
            "shop#42",
            "https://github.com/example-org/shop/issues/42",
        ] {
            assert_eq!(
                add(&mut board, &WRITE, url, None)
                    .expect_err("refused")
                    .to_string(),
                "expected the URL of a GitHub pull request (https://github.com/<owner>/<repo>/pull/<number>) or of a workflow run (https://github.com/<owner>/<repo>/actions/runs/<run id>)"
            );
        }
    }

    #[test]
    fn an_id_that_belongs_to_something_else_is_refused() {
        for other in [
            json!({"kind": "deploy", "url": "https://github.com/other-org/shop/pull/42"}),
            json!({"kind": "note", "url": PULL}),
        ] {
            let mut board = with_row(&other);
            let before = board.clone();
            assert_eq!(
                add(&mut board, &WRITE, PULL, None)
                    .expect_err("refused")
                    .to_string(),
                "deploy-shop-42 is already used for another address on this board"
            );
            assert_eq!(board, before);
        }
    }

    #[test]
    fn adding_a_requested_row_takes_it_over_and_confirms_the_request() {
        let mut board = with_row(&json!({
            "kind": "deploy", "title": "shop#42", "url": PULL, "runs": [], "order": 1,
            "status": "open", "deployState": "requested", "note": "Requested", "requestSeq": 7,
        }));

        let added = add(&mut board, &WRITE, PULL, None).expect("added");

        assert_eq!(added.events.iter().count(), 1);
        assert_eq!(board.pending_inputs().expect("well-formed").len(), 0);
        let confirmed = board
            .stored_delivery("deploy-shop-42#request")
            .is_some_and(|delivery| delivery.confirmed());
        assert!(confirmed);
        assert_eq!(
            stored(&board, ROW),
            json!({
                "kind": "deploy", "title": "shop#42", "url": PULL, "runs": [], "order": 1,
                "status": "open", "deployState": "queued", "requestSeq": 7,
                "updatedAt": WRITE.at, "seq": 8,
            })
        );
    }

    #[test]
    fn adding_an_unfinished_row_changes_nothing() {
        for state in ["queued", "deploying", "failed", "on hold"] {
            let mut board = with_row(&json!({
                "kind": "deploy", "url": PULL, "status": "open", "deployState": state, "note": "n",
            }));
            let before = board.clone();
            let added = add(&mut board, &WRITE, PULL, Some("Other")).expect("there");
            assert_eq!((added.value.as_str(), added.changed), (ROW, false));
            assert_eq!(board, before, "{state}");
        }
    }

    #[test]
    fn adding_a_finished_row_starts_a_new_round_at_the_end() {
        for (status, state) in [
            ("done", "succeeded"),
            ("dropped", "cancelled"),
            ("done", "deploying"),
            ("open", "succeeded"),
        ] {
            let mut board = board(&json!({
                ROW: {
                    "kind": "deploy", "title": "Faster search", "url": PULL, "order": 1,
                    "runs": [{"url": RUN, "state": "succeeded"}], "note": "n",
                    "status": status, "deployState": state, "resolvedAt": "2026-12-14T08:00:00Z",
                },
                "b": {"kind": "deploy", "order": 2},
            }));
            let _ = add(&mut board, &WRITE, PULL, None).expect("added");
            assert_eq!(
                stored(&board, ROW),
                json!({
                    "kind": "deploy", "title": "Faster search", "url": PULL, "order": 3,
                    "runs": [], "status": "open", "deployState": "queued",
                    "updatedAt": WRITE.at, "seq": 8,
                }),
                "{status} {state}"
            );
        }
    }

    #[test]
    fn a_run_is_added_once_and_then_updated() {
        let mut board =
            with_row(&json!({"kind": "deploy", "runs": [{"url": "x", "state": "odd"}]}));

        let first = RunReport {
            label: Some("Deploy"),
            stage: Some("staging"),
            ..report(RunState::Running)
        };
        let _ = run(&mut board, &WRITE, ROW, &first).expect("added");
        assert_eq!(
            stored(&board, ROW)["runs"],
            json!([
                {"url": "x", "state": "odd"},
                {"url": RUN, "label": "Deploy", "state": "running", "stage": "staging"},
            ])
        );

        let attempt = format!("{RUN}/attempts/2");
        let second = RunReport {
            url: &attempt,
            ..report(RunState::Succeeded)
        };
        let _ = run(&mut board, &WRITE, ROW, &second).expect("updated");
        assert_eq!(
            stored(&board, ROW)["runs"][1],
            json!({"url": RUN, "label": "Deploy", "state": "succeeded"})
        );
        assert_eq!(stored(&board, ROW)["runs"][2], Value::Null);
    }

    #[test]
    fn a_run_needs_the_address_of_a_workflow_run() {
        let mut board = with_row(&json!({"kind": "deploy"}));
        let wrong = RunReport {
            url: PULL,
            ..report(RunState::Queued)
        };
        assert_eq!(
            run(&mut board, &WRITE, ROW, &wrong)
                .expect_err("refused")
                .to_string(),
            "expected the URL of a workflow run (https://github.com/<owner>/<repo>/actions/runs/<run id>)"
        );
    }

    #[test]
    fn a_note_is_set_and_an_empty_one_removes_it() {
        let mut board = with_row(&json!({"kind": "deploy", "deployState": "on hold"}));
        let _ = note(&mut board, &WRITE, ROW, "Waits for a review").expect("written");
        assert_eq!(stored(&board, ROW)["note"], "Waits for a review");
        let _ = note(&mut board, &WRITE, ROW, "").expect("written");
        assert!(stored(&board, ROW).get("note").is_none());
        assert_eq!(stored(&board, ROW)["deployState"], "on hold");

        let _ = super::state(
            &mut board,
            &WRITE,
            ROW,
            RowState::Failed,
            Some("Rolled back"),
        )
        .expect("written");
        assert_eq!(stored(&board, ROW)["note"], "Rolled back");
    }

    #[test]
    fn only_a_deployment_of_the_board_can_be_written() {
        let mut board = board(&json!({"n": {"kind": "note"}}));
        for id in ["n", "missing"] {
            let refused = [
                super::state(&mut board, &WRITE, id, RowState::Queued, None),
                run(&mut board, &WRITE, id, &report(RunState::Queued)),
                note(&mut board, &WRITE, id, "text"),
            ];
            for result in refused {
                assert_eq!(
                    result.expect_err("refused").to_string(),
                    format!("no deployment {id} on this board")
                );
            }
        }
    }

    #[test]
    fn the_rows_are_listed_in_order_with_a_stored_state_as_it_is() {
        let board = board(&json!({
            "c": {"kind": "deploy", "order": 3, "status": "done", "deployState": "succeeded"},
            "n": {"kind": "note", "order": 1},
            "b": {
                "kind": "deploy", "order": 2, "status": "open", "deployState": "on hold",
                "title": "shop#2", "note": "n",
                "runs": [{"state": "failed"}, {"state": "running"}, {"state": "odd"}],
            },
            "a": {"kind": "deploy", "order": 2, "deployState": "failed"},
        }));

        assert_eq!(
            serde_json::to_value(rows(&board)).expect("serialises"),
            json!([
                {
                    "id": "a", "state": "failed", "finished": false, "endedRuns": 0, "runs": 0,
                    "title": "", "note": "",
                },
                {
                    "id": "b", "state": "on hold", "finished": false, "endedRuns": 1, "runs": 3,
                    "title": "shop#2", "note": "n",
                },
                {
                    "id": "c", "state": "succeeded", "finished": true, "endedRuns": 0, "runs": 0,
                    "title": "", "note": "",
                },
            ])
        );
    }
}
