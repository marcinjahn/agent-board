//! Which facts answer a wait.

use jiff::{SignedDuration, Timestamp};

use super::{Answer, KEPT_FOR, Wait, WaitFor, keep, waits};
use crate::board::Board;
use crate::deploy_follow::{DeployReadings, PullOutcome, PullState};
use crate::deploy_queue::{DeployQueue, Entry, EntryState};
use crate::deployments::RowState;
use crate::pull_request::PullRequest;

/// How long a failure outside the queue has to stand, so that one that is run again at once
/// answers nothing.
const FAILED_FOR: SignedDuration = SignedDuration::from_mins(5);

/// Takes what a successful read of the pull request at `url` says, and tells whether the board
/// changed.
pub fn note_pull(
    board: &mut Board,
    url: &str,
    state: PullState,
    title: Option<&str>,
    now: Timestamp,
) -> bool {
    let mut waits = waits(board);
    for wait in waits
        .iter_mut()
        .filter(|wait| wait.is_open() && wait.is_for_url(url))
    {
        if let Some(title) = title {
            wait.title = Some(title.to_owned());
        }
        match state {
            PullState::Open => wait.merged = false,
            PullState::Closed => wait.respond(Answer::Closed, now),
            PullState::Merged => {
                wait.merged = true;
                if wait.point == WaitFor::Merged {
                    wait.respond(Answer::Merged, now);
                }
            }
        }
    }
    keep(board, &waits)
}

/// Answers the open waits that the queue, the readings or their age answer at `now`, and tells
/// whether the board changed. Without `is_following` nothing is read, so only a finished entry
/// and the age answer.
pub fn judge_waits(
    board: &mut Board,
    queue: &DeployQueue,
    readings: &DeployReadings,
    is_following: bool,
    now: Timestamp,
) -> bool {
    let mut waits = waits(board);
    waits.retain(|wait| {
        wait.answer
            .as_ref()
            .is_none_or(|answer| now.duration_since(answer.at) < KEPT_FOR)
    });
    for wait in waits.iter_mut().filter(|wait| wait.is_open()) {
        let answer = (wait.point == WaitFor::Deployed)
            .then(|| deployment_answer(wait, queue, readings, is_following, now))
            .flatten();
        let is_over = now.duration_since(wait.since) >= KEPT_FOR;
        if let Some(answer) = answer.or(is_over.then_some(Answer::Expired)) {
            wait.respond(answer, now);
        }
    }
    keep(board, &waits)
}

fn deployment_answer(
    wait: &mut Wait,
    queue: &DeployQueue,
    readings: &DeployReadings,
    is_following: bool,
    now: Timestamp,
) -> Option<Answer> {
    let entry = queue
        .entries()
        .iter()
        .find(|entry| wait.is_for_url(&entry.url));
    let failing_since = wait.failing_since.take();
    if let Some(entry) = entry {
        return entry_answer(entry, readings, is_following);
    }
    if !is_following || !wait.merged {
        return None;
    }
    let pull = PullRequest::from_url(&wait.url)?;
    match readings.outcome_of_pull(&pull)? {
        PullOutcome::Deployed => Some(Answer::Deployed),
        PullOutcome::Failed => {
            let since = *wait.failing_since.insert(failing_since.unwrap_or(now));
            (now.duration_since(since) >= FAILED_FOR).then_some(Answer::Failed)
        }
    }
}

/// An entry that failed stays open, as somebody has to act on it, so it answers nothing yet.
fn entry_answer(entry: &Entry, readings: &DeployReadings, is_following: bool) -> Option<Answer> {
    match entry.state {
        EntryState::Taken(RowState::Succeeded) => Some(Answer::Deployed),
        EntryState::Taken(RowState::Cancelled) => Some(Answer::Cancelled),
        _ => (is_following && readings.is_settled(entry)).then_some(Answer::Deployed),
    }
}
