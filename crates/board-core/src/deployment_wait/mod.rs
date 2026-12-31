//! What a session waits for: that a pull request is merged, or that it is deployed.
//!
//! 1. A wait is kept on the session's own board, one for each address and point. It queues nothing,
//!    changes nothing in the deploy queue and gives no right.
//! 2. It is answered once, from facts: [`note_pull`] takes what a successful read of the pull
//!    request says, [`judge_waits`] what the queue and the readings say and how old the wait is.
//! 3. The answer is typed into the session and dropped once its mark came back. It says fixed words
//!    and the parsed address.
//! 4. Nothing here reads a clock or the network. The caller passes the time.

mod answer;
mod typed;

#[cfg(test)]
mod tests;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use self::answer::{judge_waits, note_pull};
pub use self::typed::{
    DueAnswer, confirm_answers_by_marks, due_answers, record_answer_failed, record_answer_sent,
};
use crate::board::Board;
use crate::hub_message::HubMessage;
use crate::pull_request::PullRequest;
use crate::time;

/// The member of a board that holds its waits.
const MEMBER: &str = "deploymentWaits";

/// How many waits without an answer one board takes.
pub const MAX_OPEN_WAITS: usize = 20;

/// After so long a wait is answered without success, and an answer nobody confirmed is dropped.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(14 * 24);

/// The point that is waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitFor {
    Merged,
    Deployed,
}

/// What a wait is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer {
    Merged,
    Deployed,
    Cancelled,
    Failed,
    Closed,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wait {
    /// The address in its normal form.
    url: String,
    #[serde(rename = "for")]
    point: WaitFor,
    #[serde(with = "time::millis")]
    since: Timestamp,
    /// Whether the pull request was read as merged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    merged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// Since when a deployment outside the queue has been read as failed.
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    failing_since: Option<Timestamp>,
    /// `None` while the wait is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answer: Option<HubMessage<Answer>>,
}

impl Wait {
    fn is_open(&self) -> bool {
        self.answer.is_none()
    }

    fn is_for_url(&self, url: &str) -> bool {
        self.url.eq_ignore_ascii_case(url)
    }

    fn respond(&mut self, answer: Answer, now: Timestamp) {
        self.failing_since = None;
        self.answer = Some(HubMessage::due(answer, now));
    }
}

/// Why a wait is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WaitRefusal {
    #[error("only the address of a pull request can be waited for")]
    NotAPullRequest,
    #[error(
        "this session already waits for {MAX_OPEN_WAITS} answers; take one back with `--none` first"
    )]
    TooMany,
}

fn waits(board: &Board) -> Vec<Wait> {
    board
        .get(MEMBER)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|wait| Wait::deserialize(wait).ok())
        .collect()
}

/// Writes `waits` and tells whether that changed the board.
fn keep(board: &mut Board, waits: &[Wait]) -> bool {
    let value = (!waits.is_empty())
        .then(|| serde_json::to_value(waits).ok())
        .flatten();
    let is_changed = board.get(MEMBER) != value.as_ref();
    if is_changed {
        board.set_member(MEMBER, value);
    }
    is_changed
}

/// The waits taken off a board, for a session that goes on under a new id.
#[derive(Debug)]
pub(crate) struct Taken(Vec<Wait>);

pub(crate) fn take(board: &mut Board) -> Taken {
    let taken = waits(board);
    keep(board, &[]);
    Taken(taken)
}

/// Adds those the board has none of itself for the same address and point, and tells whether that
/// was any.
pub(crate) fn give(board: &mut Board, Taken(given): Taken) -> bool {
    let mut waits = waits(board);
    for wait in given {
        let is_known = waits
            .iter()
            .any(|own| own.point == wait.point && own.is_for_url(&wait.url));
        if !is_known {
            waits.push(wait);
        }
    }
    keep(board, &waits)
}

/// Takes a wait for the pull request at `url`, and tells whether the board changed: the same wait
/// again changes nothing and keeps its time. The other point of an address is a wait of its own.
///
/// # Errors
///
/// Returns [`WaitRefusal`] for an address that is no pull request's and for one wait too many.
pub fn add_wait(
    board: &mut Board,
    url: &str,
    wait_for: WaitFor,
    now: Timestamp,
) -> Result<bool, WaitRefusal> {
    let url = parsed(url)?;
    let mut waits = waits(board);
    let is_same = |wait: &Wait| wait.point == wait_for && wait.is_for_url(&url);
    if waits.iter().any(|wait| is_same(wait) && wait.is_open()) {
        return Ok(false);
    }
    // An answer on its way is given up: the session asks again and is answered again.
    waits.retain(|wait| !is_same(wait));
    if waits.iter().filter(|wait| wait.is_open()).count() >= MAX_OPEN_WAITS {
        return Err(WaitRefusal::TooMany);
    }
    waits.push(Wait {
        url,
        point: wait_for,
        since: now,
        merged: false,
        title: None,
        failing_since: None,
        answer: None,
    });
    Ok(keep(board, &waits))
}

/// Takes back the waits for both points of the address, and tells whether there was one.
///
/// # Errors
///
/// Returns [`WaitRefusal::NotAPullRequest`] for an address that is no pull request's.
pub fn take_back_waits(board: &mut Board, url: &str) -> Result<bool, WaitRefusal> {
    let url = parsed(url)?;
    let mut waits = waits(board);
    waits.retain(|wait| !wait.is_for_url(&url));
    Ok(keep(board, &waits))
}

fn parsed(url: &str) -> Result<String, WaitRefusal> {
    PullRequest::from_url(url)
        .map(|pull| pull.url())
        .ok_or(WaitRefusal::NotAPullRequest)
}

/// The addresses of the open waits, each once, which are to be read each round.
#[must_use]
pub fn open_wait_urls(board: &Board) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    for wait in waits(board).into_iter().filter(Wait::is_open) {
        if !urls.iter().any(|known| wait.is_for_url(known)) {
            urls.push(wait.url);
        }
    }
    urls
}

/// The merged pull requests waited for until they are deployed, to be
/// [followed](crate::deploy_follow::Following) beside the queue's entries.
#[must_use]
pub fn waited_until_deployed(board: &Board) -> Vec<PullRequest> {
    waits(board)
        .into_iter()
        .filter(|wait| wait.is_open() && wait.merged && wait.point == WaitFor::Deployed)
        .filter_map(|wait| PullRequest::from_url(&wait.url))
        .collect()
}

/// A session that waits, as the queue's answer shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingView {
    pub sid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(rename = "for")]
    pub wait_for: WaitFor,
    #[serde(with = "time::millis")]
    pub since: Timestamp,
}

/// One open wait of one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiter {
    pub(crate) pull: PullRequest,
    pub(crate) view: WaitingView,
    merged: bool,
    pub(crate) pull_title: Option<String>,
}

impl Waiter {
    /// Whether its pull request is followed for it when the queue does not hold it.
    pub(crate) fn is_followed_outside_queue(&self) -> bool {
        self.merged && self.view.wait_for == WaitFor::Deployed
    }
}

/// The open waits of the board of the session `sid`, whose title is `title`.
#[must_use]
pub fn waiters(board: &Board, sid: &str, title: Option<&str>) -> Vec<Waiter> {
    waits(board)
        .into_iter()
        .filter(Wait::is_open)
        .filter_map(|wait| {
            Some(Waiter {
                pull: PullRequest::from_url(&wait.url)?,
                view: WaitingView {
                    sid: sid.to_owned(),
                    title: title.map(str::to_owned),
                    wait_for: wait.point,
                    since: wait.since,
                },
                merged: wait.merged,
                pull_title: wait.title,
            })
        })
        .collect()
}
