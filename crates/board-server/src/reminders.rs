//! Checks the boards for input that its session has not picked up, and reminds the user of it on
//! the desktop.
//!
//! A hand-back that no watcher is known to have taken, on a session that runs, is announced once
//! it has waited for `remind_after`, so the user can tell the session in its terminal. One that is
//! due for typed delivery is typed instead, which covers a watcher that vanished without a word.

use std::sync::Arc;
use std::time::Duration;

use board_core::board::{Board, Input, InputKind, MalformedItem};
use board_core::delivery::reminded;
use board_core::store::StoreError;
use board_core::time::{InvalidTimestamp, epoch_seconds, parse};
use board_core::typed_delivery::due;
use tokio_util::sync::CancellationToken;

use crate::error::{Error, chain};
use crate::notify::Notifier;
use crate::routes::Id;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// How often the boards are checked at most; a short `remind_after` is checked more often.
const CHECK_INTERVAL: Duration = Duration::from_secs(15);

/// The part of `remind_after` after which the boards are checked again.
const CHECKS_PER_REMIND_AFTER: u32 = 4;

/// An input to remind the user of.
#[derive(Debug, PartialEq)]
struct Reminder {
    session: String,
    item: String,
    minutes: f64,
}

impl Reminder {
    fn summary(&self) -> String {
        format!("{}: Claude has not seen your input", self.session)
    }

    fn body(&self) -> String {
        format!(
            "You handed back \u{201c}{}\u{201d} {:.0} min ago. Claude is working but not \
             watching the board. Tell it in its terminal.",
            self.item,
            // Python rounds half to even, as Rust's formatting does not promise to.
            self.minutes.round_ties_even(),
        )
    }
}

/// Why the board of one session cannot be checked for overdue input.
#[derive(Debug, thiserror::Error)]
enum CheckError {
    #[error("the item {item} was handed back without a time")]
    NoTime { item: String },
    #[error(transparent)]
    InvalidTime(#[from] InvalidTimestamp),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Malformed(#[from] MalformedItem),
}

/// What one check of the boards found.
#[derive(Debug, Default)]
struct Found {
    reminders: Vec<Reminder>,
    /// The sessions with input due for typed delivery.
    to_type_into: Vec<Id>,
}

/// Checks the boards every so often until the server stops. It has what is due for typed delivery
/// typed, and notifies of what else is overdue, unless `remind_after` is `None`.
pub(crate) async fn check_forever(
    state: Arc<AppState>,
    notifier: Notifier,
    remind_after: Option<Duration>,
    shutdown: CancellationToken,
) {
    let interval = remind_after.map_or(CHECK_INTERVAL, |remind_after| {
        CHECK_INTERVAL.min(remind_after / CHECKS_PER_REMIND_AFTER)
    });
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(interval) => {}
        }
        if let Err(error) = check(&state, &notifier, remind_after).await {
            tracing::error!("checking for overdue input failed:\n{}", chain(&error));
        }
    }
}

/// One check of the boards. The notifications are shown after the board lock is released, as
/// `notify-send` may take as long as its time limit.
async fn check(
    state: &Arc<AppState>,
    notifier: &Notifier,
    remind_after: Option<Duration>,
) -> Result<(), Error> {
    let found = state
        .with_lock(move |locked| look(locked, remind_after))
        .await?;
    for sid in found.to_type_into {
        typed_delivery::start(state, sid);
    }
    for reminder in found.reminders {
        notifier.notify(&reminder.summary(), &reminder.body()).await;
    }
    Ok(())
}

/// The sessions with input to type, and the hand-backs on live sessions that did not reach the
/// session within `remind_after` and were not announced yet, which are now noted as announced. A
/// board that cannot be checked is logged and gives neither.
fn look(locked: &mut Locked<'_>, remind_after: Option<Duration>) -> Result<Found, Error> {
    let mut found = Found::default();
    for (sid, board) in locked.all_boards()? {
        // One that cannot be read is logged as it is listed.
        let Ok(board) = board else { continue };
        if board.session().is_archived() {
            continue;
        }
        let checked = due(&board).map_err(CheckError::from).and_then(|to_type| {
            let overdue = remind_after.map_or_else(
                || Ok(Vec::new()),
                |remind_after| overdue_on(locked, &sid, &board, &to_type, remind_after),
            )?;
            Ok((to_type, overdue))
        });
        match checked {
            Ok((to_type, overdue)) => {
                locked.forget_uncheckable(&sid);
                if !to_type.is_empty() {
                    found.to_type_into.extend(Id::parse(&sid));
                }
                for (input, reminder) in overdue {
                    locked.record(reminded(&sid, &input).into());
                    locked.note_reminded(&sid, input);
                    found.reminders.push(reminder);
                }
            }
            Err(error) => locked.report_uncheckable(&sid, &error),
        }
    }
    Ok(found)
}

/// The overdue hand-backs of a board, apart from those in `to_type`, which are typed.
fn overdue_on(
    locked: &Locked<'_>,
    sid: &str,
    board: &Board,
    to_type: &[Input],
    remind_after: Duration,
) -> Result<Vec<(Input, Reminder)>, CheckError> {
    let now = epoch_seconds(locked.at());
    let due = now - remind_after.as_secs_f64();
    let mut overdue = Vec::new();
    for (input, delivery) in board.pending_inputs()? {
        if input.kind != InputKind::HandBack
            || to_type.contains(&input)
            || !delivery.may_be_unseen(remind_after, || locked.app().listeners().unheard_for(sid))
            || locked.was_reminded(sid, &input)
        {
            continue;
        }
        let Some(item) = board.item(&input.item) else {
            continue;
        };
        let handed_back_at = item.user().and_then(|user| user.at().map(parse));
        let at = epoch_seconds(handed_back_at.ok_or_else(|| CheckError::NoTime {
            item: input.item.clone(),
        })??);
        if at > due || !locked.store().is_live(sid)? {
            continue;
        }
        let reminder = Reminder {
            session: named(locked.displayed_title(sid, board).as_deref(), sid),
            item: named(item.title(), &input.item),
            minutes: (now - at) / 60.0,
        };
        overdue.push((input, reminder));
    }
    Ok(overdue)
}

/// The title of a session or item, or its id if it has none.
fn named(title: Option<&str>, id: &str) -> String {
    title
        .filter(|title| !title.is_empty())
        .unwrap_or(id)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reminder(minutes: f64) -> Reminder {
        Reminder {
            session: "Work".to_owned(),
            item: "Pick".to_owned(),
            minutes,
        }
    }

    #[test]
    fn the_minutes_are_rounded_half_to_even() {
        let rounded = |minutes| {
            let body = reminder(minutes).body();
            let after = body.split("\u{201d} ").nth(1).expect("the minutes follow");
            after.split(" min").next().expect("a number").to_owned()
        };
        assert_eq!(rounded(0.5), "0");
        assert_eq!(rounded(1.5), "2");
        assert_eq!(rounded(2.5), "2");
        assert_eq!(rounded(3.49), "3");
        assert_eq!(rounded(3.51), "4");
    }

    #[test]
    fn a_title_that_is_empty_is_no_title() {
        assert_eq!(named(Some(""), "id"), "id");
        assert_eq!(named(None, "id"), "id");
        assert_eq!(named(Some("Title"), "id"), "Title");
    }

    #[test]
    fn the_summary_names_the_session() {
        assert_eq!(
            reminder(1.0).summary(),
            "Work: Claude has not seen your input"
        );
    }
}
