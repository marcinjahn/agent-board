//! What the deploy queue is told of the sessions: how its hub stands, which session waits to be
//! accepted, and what the boards hold for it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use board_core::board::{Board, Fields, Item};
use board_core::deploy_queue::{
    AcceptedHub, DeclaredSession, DueLine, Facts, HubFacts, Offer, Question, ShownSession, Standing,
};
use board_core::pull_request::PullRequest;
use board_core::store::{LoadError, StoreError};
use board_session_host::socket_dir::SocketDirectory;
use jiff::Timestamp;

use crate::deploy_queue::is_reachable;
use crate::error::Error;
use crate::start::what_a_hub_misses;
use crate::state::{AppState, Locked};

/// Why a hub that was started is none: its session did not say so in time.
pub(crate) const DID_NOT_COME_UP: &str = "The hub did not come up.";

/// The sessions the queue knows as its hub or as one that wants to be, and how the start of one
/// stands.
#[derive(Debug, Default)]
pub(crate) struct HubSessions {
    standing: Standing,
    hub: Shown,
    /// The newest session that lives and waits to be accepted.
    declared: Option<(String, Shown)>,
    starting: bool,
    failure: Option<String>,
    missing: Option<String>,
}

impl HubSessions {
    pub fn look(locked: &Locked<'_>) -> Self {
        let queue = locked.deploy_queue();
        let start = locked.app().hub_start();
        let hub = queue.hub().and_then(|hub| standing_hub(locked, hub));
        let unchecked = start.unchecked_session();
        let declared = queue
            .declared()
            .iter()
            .filter(|declared| unchecked.as_ref() != Some(&declared.sid))
            .filter_map(|declared| living(locked, &declared.sid).map(|board| (declared, board)))
            .max_by_key(|(declared, _)| declared.since)
            .map(|(declared, board)| {
                (
                    declared.sid.clone(),
                    Shown::of(locked, &declared.sid, &board),
                )
            });
        let (standing, hub) = match (queue.hub(), hub) {
            (Some(accepted), Some(board)) => (
                standing(locked, &accepted.sid, &board),
                Shown::of(locked, &accepted.sid, &board),
            ),
            _ => (Standing::Ended, Shown::default()),
        };
        let starting = start.is_under_way();
        Self {
            standing,
            hub,
            declared,
            starting,
            failure: start.failure().or_else(|| {
                (!starting && is_overdue(locked, queue.hub())).then(|| DID_NOT_COME_UP.to_owned())
            }),
            missing: what_a_hub_misses(locked.app()),
        }
    }

    pub fn facts(&self) -> HubFacts<'_> {
        HubFacts {
            standing: self.standing,
            shown: self.hub.as_ref(),
            starting: self.starting,
            declared: self.declared.as_ref().map(|(sid, shown)| DeclaredSession {
                sid,
                shown: shown.as_ref(),
            }),
            failure: self.failure.as_deref(),
            missing: self.missing.as_deref(),
        }
    }
}

/// Whether the accepted hub was started and has not said in time that it is the hub. A start this
/// server did not make, as it was restarted since, is known by that alone.
fn is_overdue(locked: &Locked<'_>, hub: Option<&AcceptedHub>) -> bool {
    hub.is_some_and(|hub| {
        let waited = Duration::try_from(locked.at().duration_since(hub.since)).unwrap_or_default();
        !hub.declared && waited >= locked.app().start_timings.hub_declaration
    })
}

#[derive(Debug, Default)]
struct Shown {
    title: Option<String>,
    location: Option<String>,
}

impl Shown {
    fn of(locked: &Locked<'_>, sid: &str, board: &Board) -> Self {
        Self {
            title: locked.displayed_title(sid),
            location: board.link().map(|link| link.location),
        }
    }

    fn as_ref(&self) -> ShownSession<'_> {
        ShownSession {
            title: self.title.as_deref(),
            location: self.location.as_deref(),
        }
    }
}

/// Everything an answer about the queue is made from beside the queue.
#[derive(Debug)]
pub(crate) struct DeployFacts {
    hub: HubSessions,
    offers: Vec<Offer>,
    open_questions: Vec<Question>,
    now: Timestamp,
}

impl DeployFacts {
    pub fn gather(locked: &Locked<'_>) -> Result<Self, StoreError> {
        let boards = locked.store().boards()?;
        Ok(Self::of_boards(
            locked,
            boards.iter().map(|(sid, board)| (sid.as_str(), board)),
        ))
    }

    /// The facts by `boards`, which are all that can be read.
    pub fn of_boards<'b>(
        locked: &Locked<'_>,
        boards: impl IntoIterator<Item = (&'b str, &'b Board)>,
    ) -> Self {
        let asked: Vec<&Question> = locked
            .deploy_queue()
            .entries()
            .iter()
            .filter_map(|entry| entry.question.as_ref())
            .collect();
        let mut offers = Vec::new();
        let mut open_questions = Vec::new();
        for (sid, board) in boards {
            if board.session().is_archived() {
                continue;
            }
            for (id, item) in board.items().filter(|(_, item)| item.is_open()) {
                offers.extend(offer(sid, id, &item));
                let question = Question {
                    sid: sid.to_owned(),
                    item: id.to_owned(),
                };
                if asked.contains(&&question) {
                    open_questions.push(question);
                }
            }
        }
        Self {
            hub: HubSessions::look(locked),
            offers,
            open_questions,
            now: locked.at(),
        }
    }

    pub fn hub(&self) -> HubFacts<'_> {
        self.hub.facts()
    }

    /// Looks again how the hub stands, after a start of one may have begun.
    pub fn look_at_hub_again(&mut self, locked: &Locked<'_>) {
        self.hub = HubSessions::look(locked);
    }

    /// The first session's offer of a pull request.
    pub fn offer_of(&self, pull: &PullRequest) -> Option<&Offer> {
        self.offers
            .iter()
            .find(|offer| PullRequest::from_url(&offer.url).as_ref() == Some(pull))
    }

    /// The facts for a board that takes deploy requests for the repositories of `owners`.
    pub fn all<'a>(&'a self, owners: &'a BTreeSet<String>) -> Facts<'a> {
        Facts {
            hub: self.hub(),
            owners,
            offers: &self.offers,
            open_questions: &self.open_questions,
            now: self.now,
        }
    }
}

/// The lines about the deployments to type into the session now, none unless it is the accepted
/// hub.
pub(crate) fn due_lines(locked: &Locked<'_>, sid: &str) -> Vec<DueLine> {
    if !locked.deploy_queue().is_hub(sid) {
        return Vec::new();
    }
    let hub = HubSessions::look(locked);
    locked.with_deployments(|deployments| deployments.due(&hub.facts()))
}

/// Lets the queue know which of its sessions ended for good. A session whose program ended while its
/// session host runs on did not: after `/clear` the next one takes its place there.
pub(crate) fn settle_ended_hubs(locked: &mut Locked<'_>) {
    let queue = locked.deploy_queue();
    let known = queue.hub().map(|hub| &hub.sid);
    let ended: Vec<String> = known
        .into_iter()
        .chain(queue.declared().iter().map(|declared| &declared.sid))
        .filter(|sid| has_ended(locked, sid))
        .cloned()
        .collect();
    let at = locked.at();
    for sid in ended {
        locked.update_queue(|queue| queue.hub_ended(&sid, at));
    }
}

/// Learns whether the accepted hub has a session key, which its session host is asked for once.
pub(crate) async fn learn_of_hub_key(app: &Arc<AppState>) -> Result<(), Error> {
    let host = app
        .with_lock(|locked| {
            let hub = locked.deploy_queue().hub();
            Ok(hub
                .and_then(|hub| living(locked, &hub.sid))
                .and_then(|board| session_host(locked.app(), &board)))
        })
        .await?;
    if let Some((sockets, name)) = host {
        app.session_keys
            .learn_of(&sockets, &name)
            .await
            .map_err(Error::ControlSockets)?;
    }
    Ok(())
}

/// The board of the accepted hub while it lives. One that has not declared itself may still wait for
/// the user before it is live, and lives as long as its session host does.
fn standing_hub(locked: &Locked<'_>, hub: &AcceptedHub) -> Option<Board> {
    living(locked, &hub.sid).or_else(|| {
        let board = locked.store().load(&hub.sid).ok()?;
        let comes_up = !hub.declared
            && !board.session().is_archived()
            && has_session_host(locked.app(), &board);
        comes_up.then_some(board)
    })
}

/// The board of a session that runs, is not archived and can be typed into.
fn living(locked: &Locked<'_>, sid: &str) -> Option<Board> {
    let board = locked.store().load(sid).ok()?;
    let lives = !board.session().is_archived() && is_reachable(locked.store(), sid, &board);
    lives.then_some(board)
}

fn standing(locked: &Locked<'_>, sid: &str, board: &Board) -> Standing {
    if is_keyless(locked.app(), board) {
        Standing::Keyless
    } else if locked.is_paused(sid, board) {
        Standing::Paused
    } else {
        Standing::Running
    }
}

fn is_keyless(app: &AppState, board: &Board) -> bool {
    session_host(app, board)
        .is_some_and(|(sockets, name)| app.session_keys.is_without_key(&sockets, &name))
}

fn has_ended(locked: &Locked<'_>, sid: &str) -> bool {
    match locked.store().load(sid) {
        Ok(board) => {
            // One that cannot be probed is not given up for that.
            !locked.store().is_live(sid).unwrap_or(true) && !has_session_host(locked.app(), &board)
        }
        Err(LoadError::NoBoard { .. }) => true,
        Err(LoadError::Unreadable(_)) => false,
    }
}

fn has_session_host(app: &AppState, board: &Board) -> bool {
    session_host(app, board).is_some_and(|(sockets, name)| {
        name.parse()
            .is_ok_and(|name| sockets.is_claimed(&name).unwrap_or(true))
    })
}

/// The name of the session host the board is linked to, and where its control socket is.
fn session_host(app: &AppState, board: &Board) -> Option<(SocketDirectory, String)> {
    let sockets = app.config.control_sockets.clone()?;
    Some((SocketDirectory::new(sockets), board.link()?.name))
}

/// What the open item `item` offers for deploy.
fn offer(sid: &str, id: &str, item: &Item<&Fields>) -> Option<Offer> {
    if item.fields().get("deployReady")?.as_bool() != Some(true) {
        return None;
    }
    let pull = item.pull_request()?;
    Some(Offer {
        sid: sid.to_owned(),
        item: id.to_owned(),
        url: pull.url(),
        owner: pull.owner().to_owned(),
        repo: pull.repository().to_owned(),
        number: pull.number(),
        title: item.title().unwrap_or_default().to_owned(),
    })
}
