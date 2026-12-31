//! What the sessions wait for, gathered over their boards: what is read for it, followed for it and
//! shown of it, and the task that answers it.

use std::sync::Arc;
use std::time::Duration;

use board_core::board::Board;
use board_core::deploy_follow::PullState;
use board_core::deployment_wait::{
    Waiter, judge_waits, note_pull, open_wait_urls, waited_until_deployed, waiters,
};
use board_core::pull_request::PullRequest;
use tokio_util::sync::CancellationToken;

use crate::error::{Error, chain};
use crate::routes::Id;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// The merged pull requests waited for until they are deployed, each once.
pub(crate) fn followed(locked: &mut Locked<'_>) -> Result<Vec<PullRequest>, Error> {
    let mut followed = Vec::new();
    for (_, board) in readable_boards(locked)? {
        add_new(&mut followed, waited_until_deployed(&board));
    }
    Ok(followed)
}

/// The pull requests to read for the sessions that run, each once.
pub(crate) fn pulls_to_read(locked: &mut Locked<'_>) -> Result<Vec<PullRequest>, Error> {
    let mut pulls = Vec::new();
    for (sid, board) in readable_boards(locked)? {
        let urls = open_wait_urls(&board);
        if !urls.is_empty() && locked.store().is_live(&sid)? {
            add_new(
                &mut pulls,
                urls.iter().filter_map(|url| PullRequest::from_url(url)),
            );
        }
    }
    Ok(pulls)
}

/// The open waits of the sessions of `boards`.
pub(crate) fn waiters_of<'b>(
    locked: &Locked<'_>,
    boards: impl IntoIterator<Item = (&'b str, &'b Board)>,
) -> Vec<Waiter> {
    boards
        .into_iter()
        .flat_map(|(sid, board)| waiters(board, sid, locked.displayed_title(sid).as_deref()))
        .collect()
}

/// Notes what was read of a pull request on the boards of the sessions that run, has what that
/// answers typed and the waits judged again.
pub(crate) async fn note_read(
    app: &Arc<AppState>,
    pull: &PullRequest,
    state: PullState,
    title: Option<String>,
) -> Result<(), Error> {
    let url = pull.url();
    let noted = app
        .with_lock(move |locked| {
            let now = locked.at();
            change_boards(locked, |locked, sid, board| {
                Ok(locked.store().is_live(sid)?
                    && note_pull(board, &url, state, title.as_deref(), now))
            })
        })
        .await?;
    if !noted.is_empty() {
        // A merge gives the follower a pull request to read, and it may sleep with nothing due.
        app.deploy_follow.wake();
        app.waits_to_judge.notify_one();
    }
    type_into(app, &noted);
    Ok(())
}

/// Answers the waits that the queue, what was read of it or their age answer, after each
/// notification and at least every `interval`, until the server stops.
pub(crate) async fn judge_forever(
    app: Arc<AppState>,
    interval: Duration,
    shutdown: CancellationToken,
) {
    let judging = async {
        loop {
            match app.with_lock(judge).await {
                Ok(answered) => type_into(&app, &answered),
                Err(error) => {
                    tracing::error!("judging the deployment waits failed:\n{}", chain(&error));
                }
            }
            tokio::select! {
                () = app.waits_to_judge.notified() => {}
                () = tokio::time::sleep(interval) => {}
            }
        }
    };
    tokio::select! {
        () = shutdown.cancelled() => {}
        () = judging => {}
    }
}

fn judge(locked: &mut Locked<'_>) -> Result<Vec<Id>, Error> {
    let now = locked.at();
    let is_following = locked.app().config.deploy_follow;
    change_boards(locked, |locked, _, board| {
        Ok(locked.with_deployments(|deployments| {
            judge_waits(
                board,
                deployments.queue,
                deployments.readings,
                is_following,
                now,
            )
        }))
    })
}

/// Saves the boards that `change` says it changed, and answers their sessions.
fn change_boards(
    locked: &mut Locked<'_>,
    mut change: impl FnMut(&Locked<'_>, &str, &mut Board) -> Result<bool, Error>,
) -> Result<Vec<Id>, Error> {
    let mut changed = Vec::new();
    for (sid, mut board) in readable_boards(locked)? {
        if change(locked, &sid, &mut board)? {
            locked.save(&sid, &board)?;
            changed.extend(Id::parse(&sid));
        }
    }
    Ok(changed)
}

fn type_into(app: &Arc<AppState>, sessions: &[Id]) {
    for sid in sessions {
        typed_delivery::start(app, sid);
    }
}

/// One that cannot be read is logged as it is listed.
fn readable_boards(locked: &mut Locked<'_>) -> Result<Vec<(String, Board)>, Error> {
    Ok(locked
        .all_boards()?
        .into_iter()
        .filter_map(|(sid, board)| Some((sid, board.ok()?)))
        .collect())
}

fn add_new(pulls: &mut Vec<PullRequest>, found: impl IntoIterator<Item = PullRequest>) {
    for pull in found {
        if !pulls.contains(&pull) {
            pulls.push(pull);
        }
    }
}
