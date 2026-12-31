//! Keeps the state and checks of the open pull requests on the board current, as GitHub's `gh`
//! reads them, and closes the items of the finished ones. The same rounds read what the plans of
//! the sessions' initiatives name, and whether what waits in the deploy queue can be merged.
//!
//! Of the sessions, only those that run and have a hook set are looked after. The board's lock is
//! held to list what to read and to write each answer, never while `gh` runs.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use board_core::board::{Board, Fields, Item};
use board_core::commit_address::CommitAddress;
use board_core::delivery::Applied;
use board_core::deploy_lines::pulls_to_read;
use board_core::json::is_truthy;
use board_core::pull_request::PullRequest;
use futures_util::{StreamExt, stream};
use tokio_util::sync::CancellationToken;

use crate::deployment_waits;
use crate::error::{Error, chain};
use crate::github::{
    Checks, Github, GithubSettings, NotRead, PrState, PullRequestReading, READS_AT_ONCE,
    read_commit_checks, read_pull_request,
};
use crate::handlers::events::DERIVED_STATE;
use crate::handlers::initiative::named_directory;
use crate::plan_answers::{Address, Needs};
use crate::state::{AppState, Locked};
use crate::typed_delivery;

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
/// that is under way. A new automatic PR item or wait starts a round without waiting for the pause.
pub(crate) async fn refresh_forever(
    state: Arc<AppState>,
    settings: PullRequestRefreshSettings,
    shutdown: CancellationToken,
) {
    let github = Github::new(settings.github, Arc::clone(&state.github_turns));
    let refreshing = async {
        let mut failing = Failing::default();
        loop {
            if let Err(error) = refresh(&state, &github, &mut failing).await {
                tracing::error!("refreshing the pull requests failed:\n{}", chain(&error));
            }
            tokio::select! {
                () = state.pull_refresh_wanted.notified() => {}
                () = tokio::time::sleep(settings.pause) => {}
            }
        }
    };
    tokio::select! {
        () = shutdown.cancelled() => {}
        () = refreshing => {}
    }
}

/// One round: every pull request of an open item, of the queue or of a wait is read once, and what
/// it is read for is written as soon as it is, and so are the addresses that plans need and whose
/// turn it is.
async fn refresh(
    state: &Arc<AppState>,
    github: &Github,
    failing: &mut Failing,
) -> Result<(), Error> {
    let Listed {
        pull_requests,
        queued,
        waited,
        directories,
    } = state.with_lock(list).await?;
    let needs = needs_of_plans(state, &directories);
    let mut listed = pull_requests.clone();
    for pull_request in queued.iter().chain(&waited) {
        if !listed.contains(pull_request) {
            listed.push(pull_request.clone());
        }
    }
    failing.keep_only(|address| match address {
        Address::PullRequest(pull_request) if listed.contains(pull_request) => true,
        _ => needs.addresses.contains(address),
    });
    let due = state.plan_answers.begin_round(needs, &listed);
    let listed = listed.into_iter().map(Address::PullRequest);
    let mut readings = stream::iter(listed.chain(due))
        .map(|address| read(github, address))
        .buffer_unordered(READS_AT_ONCE);
    while let Some(read) = readings.next().await {
        match read {
            Read::PullRequest(pull_request, reading) => {
                failing.note(
                    &Address::PullRequest(pull_request.clone()),
                    reading.as_ref().err(),
                );
                let reading = reading.ok();
                state
                    .plan_answers
                    .note_pull_request(&pull_request, reading.clone());
                // A read that failed says nothing about whether it can be merged.
                if let Some(reading) = &reading
                    && queued.contains(&pull_request)
                {
                    note_ready(state, &pull_request, reading.is_ready()).await?;
                }
                if let Some(reading) = &reading
                    && waited.contains(&pull_request)
                {
                    let title = reading.title.clone();
                    deployment_waits::note_read(state, &pull_request, reading.state.into(), title)
                        .await?;
                }
                if pull_requests.contains(&pull_request) {
                    state
                        .with_lock(move |locked| write(locked, &pull_request, reading.as_ref()))
                        .await?;
                }
            }
            Read::Commit(commit, reading) => {
                failing.note(&Address::Commit(commit.clone()), reading.as_ref().err());
                state.plan_answers.note_commit(&commit, reading);
            }
        }
    }
    Ok(())
}

/// Notes for the deploy queue whether a pull request can be merged.
async fn note_ready(
    state: &Arc<AppState>,
    pull_request: &PullRequest,
    is_ready: bool,
) -> Result<(), Error> {
    let url = pull_request.url();
    typed_delivery::start_for_hub_after(state, move |locked| {
        let now = locked.at();
        locked.update_deployments(|_, lines, _| {
            lines.note_ready(&url, is_ready, now);
            Applied::unchanged(())
        })
    })
    .await
}

/// What `gh` said of an address, in the words of its kind.
enum Read {
    PullRequest(PullRequest, Result<PullRequestReading, NotRead>),
    Commit(CommitAddress, Result<Option<Checks>, NotRead>),
}

async fn read(github: &Github, address: Address) -> Read {
    match address {
        Address::PullRequest(pull_request) => {
            let reading = read_pull_request(github, &pull_request).await;
            Read::PullRequest(pull_request, reading)
        }
        Address::Commit(commit) => {
            let reading = read_commit_checks(github, &commit).await;
            Read::Commit(commit, reading)
        }
    }
}

/// What the refreshed sessions have to be read for.
#[derive(Default)]
struct Listed {
    /// Those of the open items, each once.
    pull_requests: Vec<PullRequest>,
    /// Those the deploy queue waits to see merged, whether or not the session that offered one
    /// still runs.
    queued: Vec<PullRequest>,
    /// Those a session that runs waits for.
    waited: Vec<PullRequest>,
    /// The initiative directories the sessions name.
    directories: BTreeSet<String>,
}

/// What the plans of the initiatives need, as the plans were last read.
fn needs_of_plans(state: &AppState, directories: &BTreeSet<String>) -> Needs {
    let mut needs = Needs::default();
    for directory in directories {
        if let Some(plan) = state.initiatives.plan(directory) {
            needs.add(plan.github_addresses());
        }
    }
    needs
}

fn list(locked: &mut Locked<'_>) -> Result<Listed, Error> {
    let queued = locked
        .with_deployments(|deployments| pulls_to_read(deployments.queue, deployments.readings));
    let mut listed = Listed {
        queued: queued
            .iter()
            .filter_map(|url| PullRequest::from_url(url))
            .collect(),
        waited: deployment_waits::pulls_to_read(locked)?,
        ..Listed::default()
    };
    for (_, board) in refreshed_boards(locked)? {
        if let Some(directory) = named_directory(&board) {
            listed.directories.insert(directory.to_owned());
        }
        for (_, item) in board.items().filter(|(_, item)| item.is_open()) {
            if let Some(pull_request) = item.pull_request()
                && !listed.pull_requests.contains(&pull_request)
            {
                listed.pull_requests.push(pull_request);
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
    reading: Option<&PullRequestReading>,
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
fn apply(item: &mut Item<&mut Fields>, reading: Option<&PullRequestReading>, stamp: &str) -> bool {
    let before = item.fields().clone();
    match reading {
        Some(PullRequestReading { state, checks, .. }) => {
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

/// The addresses that could not be read the last time, so that a failure is logged as it
/// starts and not in every round.
#[derive(Default)]
struct Failing(Vec<Address>);

impl Failing {
    fn keep_only(&mut self, is_kept: impl FnMut(&Address) -> bool) {
        self.0.retain(is_kept);
    }

    fn note(&mut self, address: &Address, failure: Option<&NotRead>) {
        let Some(reason) = failure else {
            self.0.retain(|failing| failing != address);
            return;
        };
        if !self.0.contains(address) {
            tracing::warn!("cannot read {} from GitHub: {reason}", address.url());
            self.0.push(address.clone());
        }
    }
}
