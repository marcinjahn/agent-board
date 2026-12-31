//! What the user, and the userscript for them, does with the deploy queue, and what is read of it.

use std::net::IpAddr;
use std::sync::Arc;

use board_core::board::{Board, Fields};
use board_core::delivery::Applied;
use board_core::deploy::{DeployStatus, Refusal, refused_event, taken_pull};
use board_core::deploy_lines::send_again;
use board_core::deploy_queue::{DeployQueue, DeployRequest, EntryState, HubFacts, QueueRefusal};
use board_core::deployments::WaitedRow;
use board_core::pull_request::PullRequest;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::deploy_facts::{DeployFacts, settle_ended_hubs};
use crate::deployment_waits;
use crate::error::Error;
use crate::handlers::hub_start::start_if_needed;
use crate::handlers::{optional_text, text};
use crate::routes::Id;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Where the deployment of a pull request stands.
pub(crate) fn get(locked: &Locked<'_>, query: &Fields) -> Result<Value, Error> {
    let url = query.get("url").and_then(Value::as_str);
    let pull = taken_pull(url, &locked.app().config.deploy_owners).map_err(QueueRefusal::from)?;
    status(locked, &pull, &DeployFacts::gather(locked)?)
}

fn status(locked: &Locked<'_>, pull: &PullRequest, facts: &DeployFacts) -> Result<Value, Error> {
    let queue = locked.deploy_queue();
    let item = queue.item_of(pull, locked.at());
    let session = item.as_ref().and(queue.last_hub()).map(str::to_owned);
    Ok(serde_json::to_value(DeployStatus {
        item,
        session,
        hub_listening: facts.hub().is_listening(),
    })?)
}

/// The whole queue, what is offered for it, how its hub stands and what sessions wait for.
pub(crate) fn list(locked: &Locked<'_>) -> Result<Value, Error> {
    let boards = locked.store().boards()?;
    let boards = boards.iter().map(|(sid, board)| (sid.as_str(), board));
    let facts = DeployFacts::of_boards(locked, boards.clone());
    let facts = facts.all(&locked.app().config.deploy_owners);
    let waiters = deployment_waits::waiters_of(locked, boards);
    let answer =
        locked.with_deployments(|deployments| deployments.answer_with_waiting(&facts, &waiters));
    Ok(serde_json::to_value(answer)?)
}

/// How many pull requests [`rows_of`] answers for at once.
const MAX_PULLS: usize = 50;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HeldRow {
    #[serde(flatten)]
    row: WaitedRow,
    /// Whether the accepted deploy hub runs.
    hub_live: bool,
}

/// The entry of each pull request that `pulls` names, `null` for one without an entry, in the
/// order of the request.
///
/// Any session may ask, so the answer must hold nothing but these rows.
pub(crate) fn rows_of(locked: &Locked<'_>, query: &Fields) -> Result<Value, Error> {
    let pulls = named_pulls(query.get("pulls").and_then(Value::as_str))?;
    let hub_live = DeployFacts::gather(locked)?.hub().is_usable();
    let answers = pulls
        .iter()
        .map(|pull| {
            let row = locked.deploy_queue().waited(pull);
            let row = row.map(|row| HeldRow { row, hub_live });
            json!({"pull": pull.url(), "row": row})
        })
        .collect::<Vec<_>>();
    Ok(json!({"pulls": answers}))
}

/// The pull requests of a list of addresses with white space between them.
fn named_pulls(addresses: Option<&str>) -> Result<Vec<PullRequest>, Error> {
    let addresses: Vec<&str> = addresses.unwrap_or_default().split_whitespace().collect();
    if addresses.is_empty() {
        return Err(Error::bad_request("name at least one pull request"));
    }
    if addresses.len() > MAX_PULLS {
        return Err(Error::bad_request(format!(
            "name at most {MAX_PULLS} pull requests at once"
        )));
    }
    addresses
        .into_iter()
        .map(|address| {
            PullRequest::from_url(address).ok_or_else(|| {
                Error::bad_request(format!("not the URL of a GitHub pull request: {address}"))
            })
        })
        .collect()
}

/// Puts a pull request into the queue as requested, unless its deployment is under way or done.
/// The request is then typed into the hub's session, and a hub is started if none is there.
///
/// One that nobody can take is kept for the next hub, and answered with [`Refusal::NoHub`].
pub(crate) async fn request(
    app: Arc<AppState>,
    body: Fields,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    write(Arc::clone(&app), move |locked| {
        let placed = place(locked, &body);
        if let Err(Error::Queue(refusal)) = &placed {
            let refused = refused_event(body.get("url"), refusal.status(), &refusal.to_string());
            locked.record(refused.into());
        }
        let Requested {
            pull,
            entry,
            mut facts,
        } = placed?;
        let state = locked.deploy_queue().entry(&entry)?.state;
        if !state.is_finished() {
            start_if_needed(&app, locked, remote)?;
            facts.look_at_hub_again(locked);
        }
        if state == EntryState::Requested {
            check_somebody_is_there(&facts.hub())?;
        }
        status(locked, &pull, &facts)
    })
    .await
}

/// Refuses when no hub lives, none is coming and none can be started, with what is missing for that.
fn check_somebody_is_there(hub: &HubFacts<'_>) -> Result<(), QueueRefusal> {
    match hub.missing {
        Some(missing) if hub.is_nobody_there() => Err(Refusal::NoHub {
            missing: missing.to_owned(),
        }
        .into()),
        _ => Ok(()),
    }
}

/// A pull request that was requested, with its entry, which may be an older one.
struct Requested {
    pull: PullRequest,
    entry: String,
    facts: DeployFacts,
}

fn place(locked: &mut Locked<'_>, body: &Fields) -> Result<Requested, Error> {
    let owners = &locked.app().config.deploy_owners;
    let url = body.get("url").and_then(Value::as_str);
    let pull = taken_pull(url, owners).map_err(QueueRefusal::from)?;
    let note = optional_text(body, "note")?;
    let boards = locked.store().boards()?;
    let facts = DeployFacts::of_boards(
        locked,
        boards.iter().map(|(sid, board)| (sid.as_str(), board)),
    );
    let offer = facts.offer_of(&pull);
    let title = offer
        .map(|offer| offer.title.clone())
        .or_else(|| title_of(&boards, &pull));
    let request = DeployRequest {
        url,
        title: title.as_deref(),
        note,
        offered_by: offer.map(|offer| offer.sid.as_str()),
    };
    let at = locked.at();
    let placed = locked.change_queue(|queue| queue.request(&request, owners, at))?;
    Ok(Requested {
        pull,
        entry: placed.id,
        facts,
    })
}

/// The title of a pull request by the first open item of it.
fn title_of(boards: &[(String, Board)], pull: &PullRequest) -> Option<String> {
    boards
        .iter()
        .flat_map(|(_, board)| board.items())
        .filter(|(_, item)| item.is_open() && item.pull_request().as_ref() == Some(pull))
        .find_map(|(_, item)| item.title().map(str::to_owned))
}

/// Changes the deploy note of an entry, or removes it with `null`.
pub(crate) async fn set_note(app: Arc<AppState>, entry: Id, body: Fields) -> Result<Value, Error> {
    if !body.contains_key("note") {
        return Err(Error::bad_request("note must be a text or null"));
    }
    let note = optional_text(&body, "note")?.map(str::to_owned);
    change_entry(app, entry, move |queue, id, _, at| {
        queue.set_note(id, note.as_deref(), at)
    })
    .await
}

/// Lets the hub go on with an entry it holds, and starts a hub if none is there.
pub(crate) async fn go_on(
    app: Arc<AppState>,
    entry: Id,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    write(Arc::clone(&app), move |locked| {
        let at = locked.at();
        locked.change_queue(|queue| queue.go_on(entry.as_str(), at))?;
        start_if_needed(&app, locked, remote)?;
        Ok(entry_answer(locked, &entry, &DeployFacts::gather(locked)?))
    })
    .await
}

/// Calls an entry off, or gives up one that failed.
pub(crate) async fn call_off(app: Arc<AppState>, entry: Id) -> Result<Value, Error> {
    change_entry(app, entry, DeployQueue::call_off).await
}

/// Makes the unconfirmed messages of an entry due again.
pub(crate) async fn resend(app: Arc<AppState>, entry: Id) -> Result<Value, Error> {
    write(app, move |locked| {
        let facts = DeployFacts::gather(locked)?;
        let at = locked.at();
        locked.change_deployments(|queue, lines, readings| {
            let sent = send_again(queue, lines, readings, entry.as_str(), at)?;
            let mut applied = sent.queue;
            applied.changed |= sent.lines.changed;
            applied.events.extend(sent.lines.events);
            Ok(applied)
        })?;
        Ok(entry_answer(locked, &entry, &facts))
    })
    .await
}

/// Accepts a session that says it is the deploy hub, and answers with the hub.
pub(crate) async fn accept_hub(app: Arc<AppState>, body: Fields) -> Result<Value, Error> {
    let sid = text(&body, "sid")?.to_owned();
    write(app, move |locked| {
        let at = locked.at();
        locked.change_queue(|queue| queue.accept(&sid, at))?;
        locked.app().hub_start().forget();
        Ok(hub_answer(locked, &DeployFacts::gather(locked)?))
    })
    .await
}

/// Starts a deploy hub unless one lives, comes up or waits to be accepted, and answers with how the
/// hub stands.
pub(crate) async fn start_hub(app: Arc<AppState>, remote: Option<IpAddr>) -> Result<Value, Error> {
    write(Arc::clone(&app), move |locked| {
        start_if_needed(&app, locked, remote)?;
        let facts = DeployFacts::gather(locked)?;
        check_somebody_is_there(&facts.hub())?;
        Ok(hub_answer(locked, &facts))
    })
    .await
}

fn hub_answer(locked: &Locked<'_>, facts: &DeployFacts) -> Value {
    let facts = facts.all(&locked.app().config.deploy_owners);
    let hub = locked.with_deployments(|deployments| deployments.hub_view(&facts));
    json!({"hub": hub})
}

/// The entry as the page shows it, `null` when it is gone.
fn entry_answer(locked: &Locked<'_>, entry: &Id, facts: &DeployFacts) -> Value {
    let facts = facts.all(&locked.app().config.deploy_owners);
    let entry =
        locked.with_deployments(|deployments| deployments.view(entry.as_str(), &facts).ok());
    json!({"entry": entry})
}

/// Changes an entry for the user, and answers with the entry, `null` when it is gone.
async fn change_entry<T>(
    app: Arc<AppState>,
    entry: Id,
    change: impl FnOnce(
        &mut DeployQueue,
        &str,
        &HubFacts<'_>,
        Timestamp,
    ) -> Result<Applied<T>, QueueRefusal>
    + Send
    + 'static,
) -> Result<Value, Error> {
    write(app, move |locked| {
        let facts = DeployFacts::gather(locked)?;
        let at = locked.at();
        locked.change_queue(|queue| change(queue, entry.as_str(), &facts.hub(), at))?;
        Ok(entry_answer(locked, &entry, &facts))
    })
    .await
}

/// Runs `work`, which may change the queue for the user, and types into the hub's session what has
/// become due by it.
async fn write(
    app: Arc<AppState>,
    work: impl FnOnce(&mut Locked<'_>) -> Result<Value, Error> + Send + 'static,
) -> Result<Value, Error> {
    let (reply, hub) = app
        .with_lock(move |locked| {
            settle_ended_hubs(locked);
            let reply = work(locked)?;
            let hub = locked.deploy_queue().hub();
            Ok((reply, hub.and_then(|hub| Id::parse(&hub.sid))))
        })
        .await?;
    if let Some(hub) = hub {
        typed_delivery::start(&app, &hub);
    }
    Ok(reply)
}
