//! The answer of a wait as a line typed into the session, by the rules of typed delivery: a send is
//! recorded before its first byte is written, and the mark that comes back confirms it.

use jiff::Timestamp;

use super::{Answer, Wait, WaitFor, keep, waits};
use crate::board::Board;
use crate::delivery::Applied;
use crate::delivery_mark::mark;
use crate::typed_delivery::wait_text;

/// An answer that is to be typed into the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueAnswer {
    url: String,
    wait_for: WaitFor,
    /// What the line says, without its mark.
    text: String,
}

impl DueAnswer {
    /// The message that gives the session `sid` the answer under `reference`, a number of the
    /// board's numbering.
    #[must_use]
    pub fn message(&self, sid: &str, reference: i64) -> String {
        format!("{} {}", self.text, mark(sid, reference))
    }

    fn is_of(&self, wait: &Wait) -> bool {
        wait.point == self.wait_for && wait.is_for_url(&self.url)
    }
}

fn line(wait: &Wait, answer: Answer) -> String {
    let not_deployed = "will not be deployed";
    let (what, why) = match (answer, wait.point) {
        (Answer::Merged, _) => ("merged", None),
        (Answer::Deployed, _) => ("deployed", None),
        (Answer::Cancelled, _) => (not_deployed, Some("cancelled")),
        (Answer::Failed, _) => (not_deployed, Some("failed")),
        (Answer::Closed, WaitFor::Deployed) => (not_deployed, Some("closed")),
        (Answer::Closed, WaitFor::Merged) => ("will not be merged", Some("closed")),
        (Answer::Expired, _) => ("no longer waiting after 14 days", None),
    };
    wait_text(what, &wait.url, why)
}

/// The answers due for typed delivery, the oldest first. None are while the session takes no
/// deliveries.
#[must_use]
pub fn due_answers(board: &Board) -> Vec<DueAnswer> {
    if !board.link().is_some_and(|link| link.takes_deliveries) {
        return Vec::new();
    }
    let mut due: Vec<(Timestamp, DueAnswer)> = waits(board)
        .iter()
        .filter_map(|wait| {
            let answer = wait.answer.as_ref().filter(|answer| answer.is_due())?;
            Some((
                answer.at,
                DueAnswer {
                    url: wait.url.clone(),
                    wait_for: wait.point,
                    text: line(wait, answer.kind),
                },
            ))
        })
        .collect();
    due.sort_by_key(|(at, _)| *at);
    due.into_iter().map(|(_, answer)| answer).collect()
}

/// Records that `due` is sent into the session `sid` under `reference`, as `typed_sent`. The board
/// is unchanged, and nothing may be sent, when the answer is not due any more.
pub fn record_answer_sent(
    board: &mut Board,
    sid: &str,
    due: &DueAnswer,
    reference: i64,
    now: Timestamp,
) -> Applied {
    let mut waits = waits(board);
    let Some(answer) = waits
        .iter_mut()
        .filter(|wait| due.is_of(wait))
        .find_map(|wait| wait.answer.as_mut().filter(|answer| answer.is_due()))
    else {
        return Applied::unchanged(());
    };
    answer.send(sid, reference, now);
    let event = answer.event("typed_sent", None);
    keep(board, &waits);
    Applied::changed(event)
}

/// Records that sending `due` failed, as `typed_failed`. The board is unchanged unless the answer
/// stands as sent and unconfirmed: its mark may have come back all the same.
pub fn record_answer_failed(
    board: &mut Board,
    sid: &str,
    due: &DueAnswer,
    reference: i64,
) -> Applied {
    let mut waits = waits(board);
    let Some(answer) = waits
        .iter_mut()
        .filter(|wait| due.is_of(wait))
        .find_map(|wait| {
            wait.answer
                .as_mut()
                .filter(|answer| answer.is_typed_as(sid, reference))
        })
    else {
        return Applied::unchanged(());
    };
    answer.fail();
    let event = answer.event("typed_failed", None);
    keep(board, &waits);
    Applied::changed(event)
}

/// Drops the waits whose answer's mark is among `marks`, each as `confirmed`.
pub fn confirm_answers_by_marks(board: &mut Board, marks: &[String]) -> Applied {
    let mut applied = Applied::unchanged(());
    let mut waits = waits(board);
    waits.retain(|wait| {
        let Some(answer) = wait
            .answer
            .as_ref()
            .filter(|answer| answer.is_marked_by(marks))
        else {
            return true;
        };
        applied.events.push(answer.event("confirmed", None));
        applied.changed = true;
        false
    });
    if applied.changed {
        keep(board, &waits);
    }
    applied
}
