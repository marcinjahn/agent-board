//! Keeps the state and checks of the open pull requests on the board current, as GitHub's `gh`
//! reads them, and closes the items of the finished ones.
//!
//! Only sessions that run and have a hook set are looked after. The board's lock is held to list
//! the pull requests and to write each answer, never while `gh` runs.

use std::sync::Arc;
use std::time::Duration;

use board_core::board::{Board, Fields, Item};
use board_core::json::is_truthy;
use board_core::pull_request::PullRequest;
use futures_util::{StreamExt, stream};
use tokio_util::sync::CancellationToken;

use crate::error::{Error, chain};
use crate::github::{GithubSettings, NotRead, PrState, PullRequestReading, read_pull_request};
use crate::handlers::events::DERIVED_STATE;
use crate::state::{AppState, Locked};

const READS_AT_ONCE: usize = 4;

/// How the board keeps its pull requests current.
#[derive(Debug, Clone)]
pub struct PullRequestRefreshSettings {
    pub github: GithubSettings,
    /// How long after all pull requests were read they are read again.
    pub pause: Duration,
}

impl Default for PullRequestRefreshSettings {
    fn default() -> Self {
        Self {
            github: GithubSettings::default(),
            pause: Duration::from_mins(1),
        }
    }
}

/// Reads the pull requests in rounds until the server stops, which also ends the `gh`s of a round
/// that is under way. A new automatic PR item starts a round without waiting for the pause.
pub(crate) async fn refresh_forever(
    state: Arc<AppState>,
    settings: PullRequestRefreshSettings,
    shutdown: CancellationToken,
) {
    let refreshing = async {
        let mut failing = Failing::default();
        loop {
            if let Err(error) = refresh(&state, &settings.github, &mut failing).await {
                tracing::error!("refreshing the pull requests failed:\n{}", chain(&error));
            }
            tokio::select! {
                () = state.automatic_pr_listed.notified() => {}
                () = tokio::time::sleep(settings.pause) => {}
            }
        }
    };
    tokio::select! {
        () = shutdown.cancelled() => {}
        () = refreshing => {}
    }
}

/// One round: every listed pull request is read once, and its items are written as soon as it is.
async fn refresh(
    state: &Arc<AppState>,
    github: &GithubSettings,
    failing: &mut Failing,
) -> Result<(), Error> {
    let listed = state.with_lock(open_pull_requests).await?;
    failing.keep_only(&listed);
    let mut readings = stream::iter(listed)
        .map(|pull_request| async move {
            let reading = read_pull_request(github, &pull_request).await;
            (pull_request, reading)
        })
        .buffer_unordered(READS_AT_ONCE);
    while let Some((pull_request, reading)) = readings.next().await {
        failing.note(&pull_request, reading.as_ref().err());
        state
            .with_lock(move |locked| write(locked, &pull_request, reading.ok()))
            .await?;
    }
    Ok(())
}

/// The pull requests of the open items on the refreshed sessions, each once.
fn open_pull_requests(locked: &mut Locked<'_>) -> Result<Vec<PullRequest>, Error> {
    let mut listed = Vec::new();
    for (_, board) in refreshed_boards(locked)? {
        for (_, item) in board.items().filter(|(_, item)| item.is_open()) {
            if let Some(pull_request) = item.pull_request()
                && !listed.contains(&pull_request)
            {
                listed.push(pull_request);
            }
        }
    }
    Ok(listed)
}

/// Writes what was read of `pull_request`, nothing if it could not be, to every item that is open
/// for it by now, and saves the boards on which that changes something.
fn write(
    locked: &mut Locked<'_>,
    pull_request: &PullRequest,
    reading: Option<PullRequestReading>,
) -> Result<(), Error> {
    let stamp = locked.stamp();
    for (sid, mut board) in refreshed_boards(locked)? {
        let items: Vec<String> = board
            .items()
            .filter(|(_, item)| {
                item.is_open() && item.pull_request().as_ref() == Some(pull_request)
            })
            .map(|(id, _)| id.to_owned())
            .collect();
        let mut changed = false;
        for id in items {
            let is_changed = board
                .item_mut(&id)
                .is_some_and(|mut item| apply(&mut item, reading, &stamp));
            if !is_changed {
                continue;
            }
            changed = true;
            let seq = locked.store().touch(&mut board)?;
            if let Some(mut item) = board.item_mut(&id) {
                item.set_updated_at(&stamp);
                item.set_seq(seq);
            }
        }
        if changed {
            locked.save(&sid, &board)?;
        }
    }
    Ok(())
}

/// The boards of the sessions that run and have a hook set, which is how their events, and so
/// their automatic PR items, reach the board.
fn refreshed_boards(locked: &mut Locked<'_>) -> Result<Vec<(String, Board)>, Error> {
    let mut refreshed = Vec::new();
    for (sid, board) in locked.all_boards()? {
        // One that cannot be read is logged as it is listed.
        let Ok(board) = board else { continue };
        let has_hook_set = board.link().is_some() && board.session().get(DERIVED_STATE).is_some();
        if has_hook_set && locked.store().is_live(&sid)? {
            refreshed.push((sid, board));
        }
    }
    Ok(refreshed)
}

/// Brings an open item in line with what was read, and says whether that changed it. Without a
/// reading, only values that came from an earlier one are taken back: the session's own stay.
fn apply(item: &mut Item<&mut Fields>, reading: Option<PullRequestReading>, stamp: &str) -> bool {
    let before = item.fields().clone();
    match reading {
        Some(PullRequestReading { state, checks }) => {
            item.set("prState", state.as_str());
            match checks {
                Some(checks) => item.set("checks", checks.as_str()),
                None => item.remove("checks"),
            }
            item.set("prStateRead", true);
            match state {
                PrState::Merged => close(item, "done", "Merged on GitHub.", stamp),
                PrState::Closed => {
                    close(item, "dropped", "Closed on GitHub without a merge.", stamp);
                }
                PrState::Open | PrState::Draft | PrState::Approved | PrState::ChangesRequested => {}
            }
        }
        None if item.get("prStateRead").is_some_and(is_truthy) => {
            for field in ["prState", "checks", "prStateRead"] {
                item.remove(field);
            }
        }
        None => {}
    }
    *item.fields() != before
}

fn close(item: &mut Item<&mut Fields>, status: &str, note: &str, stamp: &str) {
    item.set_status(status);
    item.set("resolvedAt", stamp);
    if !item.get("note").is_some_and(is_truthy) {
        item.set("note", note);
    }
}

/// The pull requests that could not be read the last time, so that a failure is logged as it
/// starts and not in every round.
#[derive(Default)]
struct Failing(Vec<PullRequest>);

impl Failing {
    fn keep_only(&mut self, listed: &[PullRequest]) {
        self.0.retain(|failing| listed.contains(failing));
    }

    fn note(&mut self, pull_request: &PullRequest, failure: Option<&NotRead>) {
        let Some(reason) = failure else {
            self.0.retain(|failing| failing != pull_request);
            return;
        };
        if !self.0.contains(pull_request) {
            tracing::warn!("cannot read {} from GitHub: {reason}", pull_request.url());
            self.0.push(pull_request.clone());
        }
    }
}
