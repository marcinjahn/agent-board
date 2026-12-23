//! Deploy requests: a pull request put on the board of the deploy hub, the session that
//! deploys it.
//!
//! A request is addressed by the URL of the pull request. Its board item is called
//! `deploy-{repo}-{number}` on every board, so the request is found again wherever it was last
//! put. Asking for one that is under way or done changes nothing and tells where it is.
//!
//! A request reaches its hub through a watcher that listens, or typed into the hub's session as a
//! message (see [`typed_delivery`](crate::typed_delivery)). One on the board of a session that
//! neither way reaches, and that has ended or cannot have seen it, is called off, so that the pull
//! request can be requested from a hub that can be reached.
//!
//! Every request is recorded as `deploy_requested`, a refusal too, and the withdrawal of a
//! stranded one as `deploy_request_withdrawn`. Each event is recorded after the board it tells
//! of is saved. The caller holds the board-write lock around [`Deploys::request`], and passes the
//! time: nothing here reads a clock.

use std::collections::BTreeSet;
use std::time::Duration;

use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::board::{Board, Fields, InputKind, Item, MalformedItem};
use crate::deployments::{self, Address, REQUESTED, RowState};
use crate::events::{EventLog, PendingEvent, PendingEvents};
use crate::pull_request::PullRequest;
use crate::store::{Store, StoreError};
use crate::time::{epoch_seconds, format_seconds};

/// How long a session whose watcher ended counts as between two watchers, and so as a hub that
/// still takes requests.
pub const HUB_GRACE: Duration = Duration::from_secs(300);

/// The deploy states that end a request.
const DEPLOY_OVER: [&str; 3] = [
    RowState::Succeeded.as_str(),
    RowState::Failed.as_str(),
    RowState::Cancelled.as_str(),
];

/// A request the board turns down, with the HTTP status it is answered with.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("expected the URL of a GitHub pull request")]
    NotAPullRequest,
    #[error("deploy requests are not taken for repositories of {owner}")]
    ForeignOwner { owner: String },
    /// The hub's board has another deployment under the id of this one, such as that of the pull
    /// request of the same number in a repository of the same name.
    #[error("{0} is already used for another address on this board")]
    IdTaken(String),
    #[error("no deploy hub can be reached; start one with /deploy-hub")]
    NoHub,
}

impl Refusal {
    #[must_use]
    pub const fn status(&self) -> u16 {
        match self {
            Self::NotAPullRequest => 400,
            Self::ForeignOwner { .. } => 403,
            Self::IdTaken(_) => 409,
            Self::NoHub => 503,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DeployError {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Malformed(#[from] MalformedItem),
}

/// The ways a deploy request can reach a session now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubPresence {
    /// Whether a watcher of the session is connected.
    pub listening: bool,
    /// Whether the session's watcher ended less than [`HUB_GRACE`] ago, other than by a signal,
    /// and the session still runs.
    pub between_watchers: bool,
    /// Whether the session runs and its session host takes messages to type.
    pub takes_deliveries: bool,
}

impl HubPresence {
    const fn is_reachable(self) -> bool {
        self.listening || self.between_watchers || self.takes_deliveries
    }
}

/// Where a pull request's deployment stands: the item as the API shows it, the session whose board
/// holds it, and whether a deploy hub can be reached now, whichever way.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeployStatus {
    pub item: Option<Fields>,
    pub session: Option<String>,
    #[serde(rename = "hubListening")]
    pub hub_listening: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    Queued,
    Unchanged,
}

impl Placement {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Unchanged => "unchanged",
        }
    }
}

/// A pull request that deploy requests are taken for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pull {
    item_id: String,
    repo: String,
    number: u64,
    /// The URL in its normal form, whichever way the request wrote it.
    url: String,
    address: Address,
}

/// The deploy requests of one state directory.
pub struct Deploys<'a, P> {
    store: &'a Store,
    events: &'a EventLog,
    /// GitHub owners, lowercased, whose pull requests are taken.
    owners: &'a BTreeSet<String>,
    /// How long after its last report an input is reported once more.
    redeliver_after: Duration,
    /// How a session can be reached, by its id and board.
    presence: P,
}

impl<'a, P: Fn(&str, &Board) -> HubPresence> Deploys<'a, P> {
    pub const fn new(
        store: &'a Store,
        events: &'a EventLog,
        owners: &'a BTreeSet<String>,
        redeliver_after: Duration,
        presence: P,
    ) -> Self {
        Self {
            store,
            events,
            owners,
            redeliver_after,
            presence,
        }
    }

    /// Where the deployment of the pull request stands at `at`.
    ///
    /// # Errors
    ///
    /// Returns [`DeployError::Refused`] unless `url` is that of a pull request of a known owner,
    /// and [`DeployError::Store`] when the boards cannot be listed.
    pub fn status(&self, url: Option<&str>, at: Timestamp) -> Result<DeployStatus, DeployError> {
        let pull = self.parse_pull(url)?;
        let boards = self.store.boards()?;
        let found = find_deploy(&boards, &pull);
        let hub_listening = self.hub(&boards).is_some();
        Ok(self.deploy_status(&pull, &boards, found, hub_listening, at)?)
    }

    /// Puts the pull request on the hub's board as requested, unless its deployment is under way
    /// or done, and records the request, or its refusal, at `at`.
    ///
    /// `url` is the request's `url` as it came, which is recorded as it is when the request is
    /// refused.
    ///
    /// # Errors
    ///
    /// Returns [`DeployError::Refused`] when `url` is not that of a pull request of a known
    /// owner, when no deploy hub can be reached or when the hub's board uses the id for something
    /// else, and [`DeployError::Store`] when a board cannot be read or saved.
    pub fn request(&self, url: Option<&Value>, at: Timestamp) -> Result<DeployStatus, DeployError> {
        match self.place(url.and_then(Value::as_str), at) {
            Ok((status, event)) => {
                PendingEvents::from(event).record(self.events, at);
                Ok(status)
            }
            Err(DeployError::Refused(refusal)) => {
                let event = PendingEvent::new(
                    "deploy_requested",
                    [
                        ("url", url.cloned().unwrap_or(Value::Null)),
                        ("outcome", "refused".into()),
                        ("status", refusal.status().into()),
                        ("error", refusal.to_string().into()),
                    ],
                );
                PendingEvents::from(event).record(self.events, at);
                Err(refusal.into())
            }
            Err(error) => Err(error),
        }
    }

    fn place(
        &self,
        url: Option<&str>,
        at: Timestamp,
    ) -> Result<(DeployStatus, PendingEvent), DeployError> {
        let pull = self.parse_pull(url)?;
        let mut boards = self.store.boards()?;
        let found = find_deploy(&boards, &pull);
        let hub = self.hub(&boards);
        let mut stranded = None;

        if let Some(found) = found {
            let (sid, board) = &boards[found];
            let item = existing(board, &pull.item_id);
            let deployed = item.deploy_state() == Some(RowState::Succeeded.as_str())
                || item.status() == Some("done");
            let under_way = item.is_open()
                && item
                    .deploy_state()
                    .is_none_or(|state| !DEPLOY_OVER.contains(&state));
            if deployed || under_way {
                if hub.is_none() || !self.is_stranded(sid, board, &pull.item_id)? {
                    let status =
                        self.deploy_status(&pull, &boards, Some(found), hub.is_some(), at)?;
                    let event = requested_event(&status, Placement::Unchanged);
                    return Ok((status, event));
                }
                stranded = Some(found);
            }
        }

        let hub = hub.ok_or(Refusal::NoHub)?;
        let (_, board) = &boards[hub];
        if board
            .item(&pull.item_id)
            .is_some_and(|item| !deployments::is_row_of(&item, &pull.address))
        {
            return Err(Refusal::IdTaken(pull.item_id).into());
        }
        if let Some(stranded) = stranded {
            self.withdraw(&mut boards[stranded], &pull.item_id, at)?;
        }
        self.put_request(&mut boards[hub], &pull, at)?;
        let status = self.deploy_status(&pull, &boards, Some(hub), true, at)?;
        let event = requested_event(&status, Placement::Queued);
        Ok((status, event))
    }

    fn parse_pull(&self, url: Option<&str>) -> Result<Pull, Refusal> {
        let address = url
            .and_then(PullRequest::from_url)
            .ok_or(Refusal::NotAPullRequest)?;
        let owner = address.owner().to_owned();
        if !self.owners.contains(&owner.to_ascii_lowercase()) {
            return Err(Refusal::ForeignOwner { owner });
        }
        let (repo, number, url) = (
            address.repository().to_owned(),
            address.number(),
            address.url(),
        );
        let address = Address::PullRequest(address);
        Ok(Pull {
            item_id: address.row_id(),
            repo,
            number,
            url,
            address,
        })
    }

    /// The presence of the session if its board takes deploy requests and one can reach it.
    fn hub_presence(&self, sid: &str, board: &Board) -> Option<HubPresence> {
        let session = board.session();
        if !session.accepts_deploy_requests() || session.is_archived() {
            return None;
        }
        Some((self.presence)(sid, board)).filter(|presence| presence.is_reachable())
    }

    /// The board a new request goes to: that of a session whose watcher is connected before that
    /// of one that can only be reached otherwise, and among those the one written to last.
    fn hub(&self, boards: &[(String, Board)]) -> Option<usize> {
        boards
            .iter()
            .enumerate()
            .filter_map(|(index, (sid, board))| {
                let presence = self.hub_presence(sid, board)?;
                Some((index, presence.listening, board.seq(), sid.as_str()))
            })
            .max_by_key(|&(_, listening, seq, sid)| (listening, seq, sid))
            .map(|(index, ..)| index)
    }

    /// Whether a request waits on a board whose session is not going to take it: the board no
    /// longer accepts deploy requests or no way leads to its session, and the session has ended or
    /// cannot have seen the request. A running session that can have seen it, from a watcher, typed
    /// or from `sb show`, may be deploying the pull request without having said so yet, so it keeps
    /// the request.
    fn is_stranded(&self, sid: &str, board: &Board, item_id: &str) -> Result<bool, DeployError> {
        let held = match board.item(item_id) {
            Some(item) => item.held_input(item_id)?,
            None => None,
        };
        let Some(held) = held else {
            return Ok(false);
        };
        if held.kind != InputKind::Request || self.hub_presence(sid, board).is_some() {
            return Ok(false);
        }
        Ok(!self.store.is_live(sid)? || board.delivery(&held).how_seen().is_none())
    }

    /// Calls off a request on the board it is stranded on, so that the pull request can be
    /// requested from another hub without its former one deploying it too when it comes back.
    fn withdraw(
        &self,
        (sid, board): &mut (String, Board),
        item_id: &str,
        at: Timestamp,
    ) -> Result<(), DeployError> {
        let reference = match board.item(item_id) {
            Some(item) => item.held_input(item_id)?.and_then(|held| held.reference),
            None => None,
        };
        let seq = self.store.touch(board)?;
        let stamp = format_seconds(at);
        if let Some(mut item) = board.item_mut(item_id) {
            item.set("status", "dropped");
            item.set("deployState", RowState::Cancelled.as_str());
            item.set("note", "Taken over by the deploy hub that listens now");
            item.set("resolvedAt", stamp.as_str());
            item.set_updated_at(&stamp);
            item.set_seq(seq);
        }
        self.store.save(sid, board)?;
        let event = PendingEvent::new(
            "deploy_request_withdrawn",
            [
                ("session", sid.as_str().into()),
                ("item", item_id.into()),
                ("ref", reference.map_or(Value::Null, Value::from)),
            ],
        );
        PendingEvents::from(event).record(self.events, at);
        Ok(())
    }

    /// Creates the request's item on the hub's board, or renews the one it has there.
    fn put_request(
        &self,
        (sid, board): &mut (String, Board),
        pull: &Pull,
        at: Timestamp,
    ) -> Result<(), StoreError> {
        if board.item(&pull.item_id).is_none() {
            let title = deployments::pull_request_title(&pull.repo, pull.number);
            let row = deployments::new_row(board, &pull.repo, Some(pull.number), &title, &pull.url);
            board.insert_item(&pull.item_id, row);
        }
        let stamp = format_seconds(at);
        if let Some(mut item) = board.item_mut(&pull.item_id) {
            if item.url().is_none() {
                item.set("url", pull.url.as_str());
            }
            item.set("status", "open");
            item.set("deployState", REQUESTED);
            item.set("note", "Requested from the pull request page");
            item.remove("resolvedAt");
            item.set("requestedAt", stamp.as_str());
            item.set_updated_at(&stamp);
        }
        board.session_mut().set_updated_at(&stamp);
        let seq = self.store.touch(board)?;
        if let Some(mut item) = board.item_mut(&pull.item_id) {
            item.set("requestSeq", seq);
            item.set_seq(seq);
        }
        self.store.save(sid, board)
    }

    fn deploy_status(
        &self,
        pull: &Pull,
        boards: &[(String, Board)],
        found: Option<usize>,
        hub_listening: bool,
        at: Timestamp,
    ) -> Result<DeployStatus, MalformedItem> {
        let found = found.map(|index| &boards[index]);
        let item = found
            .map(|(_, board)| {
                board.item_view(&pull.item_id, epoch_seconds(at), self.redeliver_after)
            })
            .transpose()?
            .flatten();
        Ok(DeployStatus {
            item,
            session: found.map(|(sid, _)| sid.clone()),
            hub_listening,
        })
    }
}

/// The index of the board that holds the most recent deployment of the pull request: the one
/// whose item for it was written last, on any board.
fn find_deploy(boards: &[(String, Board)], pull: &Pull) -> Option<usize> {
    let url = pull.url.to_lowercase();
    boards
        .iter()
        .enumerate()
        .filter_map(|(index, (sid, board))| {
            let item = board.item(&pull.item_id)?;
            (item.url()?.to_lowercase() == url).then_some((item.seq(), sid.as_str(), index))
        })
        .max_by_key(|&(seq, sid, _)| (seq, sid))
        .map(|(.., index)| index)
}

fn requested_event(status: &DeployStatus, placement: Placement) -> PendingEvent {
    let field = |key: &str| {
        status
            .item
            .as_ref()
            .and_then(|item| item.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    PendingEvent::new(
        "deploy_requested",
        [
            (
                "session",
                status.session.as_deref().map_or(Value::Null, Value::from),
            ),
            ("item", field("id")),
            ("ref", field("requestSeq")),
            ("url", field("url")),
            ("outcome", placement.as_str().into()),
        ],
    )
}

/// The item of a board that was found to hold one.
fn existing<'a>(board: &'a Board, item_id: &str) -> Item<&'a Fields> {
    board
        .item(item_id)
        .unwrap_or_else(|| unreachable!("the board was found by its item {item_id}"))
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};

    use rustix::fs::{FlockOperation, flock};
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::deployments::DeploymentError;

    const AT: &str = "2026-12-15T10:20:30Z";
    const PULL: &str = "https://github.com/acmegroup/shop/pull/42";

    struct Fixture {
        _directory: TempDir,
        store: Store,
        events: EventLog,
        owners: BTreeSet<String>,
        presence: Vec<(&'static str, HubPresence)>,
    }

    const REDELIVER_AFTER: Duration = Duration::from_secs(300);
    const ABSENT: HubPresence = HubPresence {
        listening: false,
        between_watchers: false,
        takes_deliveries: false,
    };
    const LISTENING: HubPresence = HubPresence {
        listening: true,
        ..ABSENT
    };
    const BETWEEN: HubPresence = HubPresence {
        between_watchers: true,
        ..ABSENT
    };
    const TYPED_INTO: HubPresence = HubPresence {
        takes_deliveries: true,
        ..ABSENT
    };

    impl Fixture {
        fn new() -> Self {
            let directory = tempfile::tempdir().expect("temporary directory");
            Self {
                store: Store::new(directory.path()),
                events: EventLog::new(directory.path()),
                owners: BTreeSet::from(["acmegroup".to_owned()]),
                presence: Vec::new(),
                _directory: directory,
            }
        }

        fn put(&self, sid: &str, value: Value) {
            let board = Board::from_value(value).expect("a session board");
            self.store.save(sid, &board).expect("saved");
        }

        fn load(&self, sid: &str) -> Value {
            serde_json::to_value(self.store.load(sid).expect("readable")).expect("serializes")
        }

        fn hub(&mut self, sid: &'static str, presence: HubPresence) {
            self.presence.push((sid, presence));
        }

        fn desk(&self) -> Deploys<'_, impl Fn(&str, &Board) -> HubPresence> {
            let known = self.presence.clone();
            Deploys::new(
                &self.store,
                &self.events,
                &self.owners,
                REDELIVER_AFTER,
                move |sid: &str, _: &Board| {
                    known
                        .iter()
                        .find(|(known, _)| *known == sid)
                        .map_or(ABSENT, |(_, presence)| *presence)
                },
            )
        }

        fn request(&self, url: &str) -> Result<DeployStatus, DeployError> {
            self.desk().request(Some(&json!(url)), at())
        }

        fn events(&self) -> Vec<Value> {
            self.events
                .recorded_events()
                .expect("readable")
                .into_iter()
                .map(Value::Object)
                .collect()
        }

        fn lock_lifeline(&self, sid: &str) -> File {
            let path = self.store.lifeline_file(sid);
            fs::create_dir_all(path.parent().expect("a directory")).expect("lifelines directory");
            let lifeline = File::create(path).expect("lifeline");
            flock(&lifeline, FlockOperation::NonBlockingLockExclusive).expect("lock");
            lifeline
        }
    }

    fn at() -> Timestamp {
        AT.parse().expect("a timestamp")
    }

    fn refused(result: Result<DeployStatus, DeployError>) -> Refusal {
        match result {
            Err(DeployError::Refused(refusal)) => refusal,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn keys(value: &Value) -> Vec<&str> {
        value
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    fn hub_board(seq: i64) -> Value {
        json!({
            "version": 1, "seq": seq, "deliveries": {},
            "session": {"title": "Hub", "acceptsDeployRequests": true, "updatedAt": "2026-12-14T08:00:00Z"},
            "items": {},
        })
    }

    fn with_items(mut board: Value, items: Value) -> Value {
        board["items"] = items;
        board
    }

    fn pull_request_item(deploy_state: &str, status: &str, seq: i64) -> Value {
        json!({
            "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42", "url": PULL,
            "runs": [], "order": 1, "status": status, "deployState": deploy_state,
            "note": "n", "requestedAt": "2026-12-14T08:00:00Z", "updatedAt": "2026-12-14T08:00:00Z",
            "requestSeq": seq, "seq": seq,
        })
    }

    fn parse(url: &str) -> Result<Pull, Refusal> {
        let fixture = Fixture::new();
        fixture.desk().parse_pull(Some(url))
    }

    #[test]
    fn a_pull_request_url_gives_the_item_and_the_normal_url() {
        let pull = parse("https://github.com/acmegroup/shop.api/pull/7").expect("a pull request");

        assert_eq!(pull.item_id, "deploy-shop.api-7");
        assert_eq!(pull.repo, "shop.api");
        assert_eq!(pull.number, 7);
        assert_eq!(pull.url, "https://github.com/acmegroup/shop.api/pull/7");
    }

    #[test]
    fn what_follows_the_number_after_a_separator_is_ignored() {
        for url in [
            "https://github.com/acmegroup/shop/pull/42/files",
            "https://github.com/acmegroup/shop/pull/42?x",
            "https://github.com/acmegroup/shop/pull/42#y",
            "https://github.com/acmegroup/shop/pull/42/",
        ] {
            let pull = parse(url).expect("a pull request");
            assert_eq!(pull.item_id, "deploy-shop-42", "{url}");
            assert_eq!(
                pull.url, "https://github.com/acmegroup/shop/pull/42",
                "{url}"
            );
        }
    }

    #[test]
    fn anything_else_is_not_a_pull_request() {
        for url in [
            "https://github.com/acmegroup/shop/pull/0",
            "https://github.com/acmegroup/shop/pull/042",
            "https://github.com/acmegroup/shop/pull/4x",
            "https://github.com/acmegroup/shop/pull/42x",
            "https://github.com/acmegroup/shop/pull/-1",
            "https://github.com/acmegroup/shop/pull/",
            "https://github.com/acmegroup/shop/pulls/42",
            "https://github.com/acmegroup/shop/issues/42",
            "https://github.com/acmegroup/pull/42",
            "https://github.com/acmegroup/shop/pull/99999999999999999999999",
            "https://github.com/acmegroup/shop/pull/42\n",
            "https://github.com/acmegroup/shop/pull/42/a\nb",
            " https://github.com/acmegroup/shop/pull/42",
            "http://github.com/acmegroup/shop/pull/42",
            "https://www.github.com/acmegroup/shop/pull/42",
            "https://gitlab.com/acmegroup/shop/pull/42",
            "https://github.com.evil.example/acmegroup/shop/pull/42",
            "https://github.com/acmegroup/shop/pull/42",
            "",
        ] {
            assert_eq!(parse(url), Err(Refusal::NotAPullRequest), "{url:?}");
        }
    }

    #[test]
    fn a_missing_or_foreign_typed_url_is_not_a_pull_request() {
        let fixture = Fixture::new();

        assert_eq!(
            fixture.desk().parse_pull(None),
            Err(Refusal::NotAPullRequest)
        );
        assert_eq!(
            refused(fixture.desk().request(Some(&json!(42)), at())),
            Refusal::NotAPullRequest
        );
        assert_eq!(
            refused(fixture.desk().request(Some(&Value::Null), at())),
            Refusal::NotAPullRequest
        );
    }

    #[test]
    fn an_owner_that_is_not_configured_is_refused_with_its_own_spelling() {
        let refusal = parse("https://github.com/Acme/shop/pull/1").expect_err("refused");

        assert_eq!(
            refusal,
            Refusal::ForeignOwner {
                owner: "Acme".into()
            }
        );
        assert_eq!(refusal.status(), 403);
        assert_eq!(
            refusal.to_string(),
            "deploy requests are not taken for repositories of Acme"
        );
    }

    #[test]
    fn the_owner_is_matched_in_lower_case() {
        let mut fixture = Fixture::new();
        fixture.owners = BTreeSet::from(["acme".to_owned()]);

        let pull = fixture
            .desk()
            .parse_pull(Some("https://github.com/ACME/shop/pull/1"));

        assert_eq!(
            pull.expect("taken").url,
            "https://github.com/ACME/shop/pull/1"
        );
    }

    #[test]
    fn the_refusals_carry_their_status_and_message() {
        assert_eq!(
            (
                Refusal::NotAPullRequest.status(),
                Refusal::NotAPullRequest.to_string()
            ),
            (400, "expected the URL of a GitHub pull request".to_owned())
        );
        assert_eq!(
            (Refusal::NoHub.status(), Refusal::NoHub.to_string()),
            (
                503,
                "no deploy hub can be reached; start one with /deploy-hub".to_owned()
            )
        );
        let taken = Refusal::IdTaken("deploy-shop-42".to_owned());
        assert_eq!(taken.status(), 409);
        assert_eq!(
            taken.to_string(),
            DeploymentError::IdTaken("deploy-shop-42".to_owned()).to_string()
        );
    }

    #[test]
    fn a_request_without_a_hub_is_refused_and_recorded() {
        let mut fixture = Fixture::new();
        fixture.put("idle", hub_board(1));
        fixture.hub("idle", ABSENT);

        let refusal = refused(fixture.request(PULL));

        assert_eq!(refusal, Refusal::NoHub);
        assert_eq!(
            fixture.events(),
            [json!({
                "at": "2026-12-15T10:20:30.000Z", "event": "deploy_requested", "url": PULL,
                "outcome": "refused", "status": 503,
                "error": "no deploy hub can be reached; start one with /deploy-hub",
            })]
        );
    }

    #[test]
    fn a_refusal_is_recorded_with_the_url_as_it_came() {
        let fixture = Fixture::new();

        fixture
            .desk()
            .request(Some(&json!(["x"])), at())
            .expect_err("refused");
        fixture.desk().request(None, at()).expect_err("refused");
        fixture
            .request("https://github.com/acme/shop/pull/1")
            .expect_err("refused");

        let events = fixture.events();
        let summary: Vec<_> = events
            .iter()
            .map(|event| (&event["url"], &event["status"], &event["error"]))
            .collect();
        assert_eq!(
            summary,
            [
                (
                    &json!(["x"]),
                    &json!(400),
                    &json!("expected the URL of a GitHub pull request")
                ),
                (
                    &Value::Null,
                    &json!(400),
                    &json!("expected the URL of a GitHub pull request")
                ),
                (
                    &json!("https://github.com/acme/shop/pull/1"),
                    &json!(403),
                    &json!("deploy requests are not taken for repositories of acme")
                ),
            ]
        );
        assert_eq!(
            keys(&events[1]),
            ["at", "event", "url", "outcome", "status", "error"]
        );
    }

    #[test]
    fn a_request_creates_the_item_in_the_order_the_board_always_wrote_it() {
        let mut fixture = Fixture::new();
        fixture.put("hub", hub_board(5));
        fixture.hub("hub", LISTENING);

        let status = fixture
            .request("https://github.com/acmegroup/shop/pull/42/files")
            .expect("queued");

        let board = fixture.load("hub");
        let item = &board["items"]["deploy-shop-42"];
        assert_eq!(
            item,
            &json!({
                "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42", "url": PULL,
                "runs": [], "order": 1, "status": "open", "deployState": "requested",
                "note": "Requested from the pull request page",
                "requestedAt": AT, "updatedAt": AT, "requestSeq": 6, "seq": 6,
            })
        );
        assert_eq!(
            keys(item),
            [
                "kind",
                "repo",
                "number",
                "title",
                "url",
                "runs",
                "order",
                "status",
                "deployState",
                "note",
                "requestedAt",
                "updatedAt",
                "requestSeq",
                "seq",
            ]
        );
        assert_eq!(board["seq"], 6);
        assert_eq!(board["session"]["updatedAt"], AT);
        let mut shown = item.as_object().expect("an object").clone();
        let derived = json!({
            "id": "deploy-shop-42", "pending": true, "deliveries": 0, "woken": false,
            "unconfirmed": false,
        });
        shown.extend(derived.as_object().expect("an object").clone());
        assert_eq!(
            serde_json::to_value(&status).expect("serializes"),
            json!({"item": shown, "session": "hub", "hubListening": true})
        );
        assert_eq!(
            keys(&serde_json::to_value(&status).expect("serializes")),
            ["item", "session", "hubListening"]
        );
    }

    #[test]
    fn a_queued_request_is_recorded_with_the_item_it_went_to() {
        let mut fixture = Fixture::new();
        fixture.put("hub", hub_board(5));
        fixture.hub("hub", LISTENING);

        fixture.request(PULL).expect("queued");

        let events = fixture.events();
        assert_eq!(
            events,
            [json!({
                "at": "2026-12-15T10:20:30.000Z", "event": "deploy_requested", "session": "hub",
                "item": "deploy-shop-42", "ref": 6, "url": PULL, "outcome": "queued",
            })]
        );
        assert_eq!(
            keys(&events[0]),
            ["at", "event", "session", "item", "ref", "url", "outcome"]
        );
    }

    #[test]
    fn orders_count_up_over_numbers_only() {
        let mut fixture = Fixture::new();
        fixture.put(
            "hub",
            with_items(
                hub_board(5),
                json!({
                    "a": {"order": 3}, "b": {"order": 2.5}, "c": {"order": "9"}, "d": {"order": null},
                    "e": {}, "f": {"order": [10]},
                }),
            ),
        );
        fixture.hub("hub", LISTENING);

        fixture.request(PULL).expect("queued");
        assert_eq!(fixture.load("hub")["items"]["deploy-shop-42"]["order"], 4);

        fixture.put(
            "hub",
            with_items(
                hub_board(5),
                json!({"a": {"order": 1}, "b": {"order": 2.5}}),
            ),
        );
        fixture.request(PULL).expect("queued");
        assert_eq!(fixture.load("hub")["items"]["deploy-shop-42"]["order"], 3.5);

        fixture.put(
            "hub",
            with_items(hub_board(5), json!({"a": {"order": 7.0}})),
        );
        fixture.request(PULL).expect("queued");
        assert_eq!(fixture.load("hub")["items"]["deploy-shop-42"]["order"], 8.0);

        fixture.put("hub", with_items(hub_board(5), json!({"a": {"order": -4}})));
        fixture.request(PULL).expect("queued");
        assert_eq!(fixture.load("hub")["items"]["deploy-shop-42"]["order"], -3);
    }

    #[test]
    fn an_open_request_comes_back_unchanged() {
        let mut fixture = Fixture::new();
        for state in ["requested", "running", "waiting"] {
            let board = with_items(
                hub_board(5),
                json!({"deploy-shop-42": pull_request_item(state, "open", 4)}),
            );
            fixture.put("hub", board.clone());
            fixture.hub("hub", LISTENING);

            let status = fixture.request(PULL).expect("unchanged");

            assert_eq!(fixture.load("hub"), board, "{state}");
            assert_eq!(status.session.as_deref(), Some("hub"));
            assert_eq!(status.item.expect("item")["deployState"], json!(state));
        }
        let events = fixture.events();
        assert_eq!(
            events[0],
            json!({
                "at": "2026-12-15T10:20:30.000Z", "event": "deploy_requested", "session": "hub",
                "item": "deploy-shop-42", "ref": 4, "url": PULL, "outcome": "unchanged",
            })
        );
        assert_eq!(
            keys(&events[0]),
            ["at", "event", "session", "item", "ref", "url", "outcome"]
        );
    }

    #[test]
    fn a_deployed_request_comes_back_unchanged_even_without_a_hub() {
        let fixture = Fixture::new();
        let succeeded = with_items(
            hub_board(5),
            json!({"deploy-shop-42": pull_request_item("succeeded", "open", 4)}),
        );
        fixture.put("old", succeeded);

        let status = fixture.request(PULL).expect("unchanged");

        assert!(!status.hub_listening);
        assert_eq!(status.session.as_deref(), Some("old"));

        let done = with_items(
            hub_board(5),
            json!({"deploy-shop-42": pull_request_item("running", "done", 4)}),
        );
        fixture.put("old", done.clone());
        fixture.request(PULL).expect("unchanged");
        assert_eq!(fixture.load("old"), done);
    }

    #[test]
    fn a_finished_request_is_put_again_in_place() {
        for state in ["failed", "cancelled"] {
            let mut fixture = Fixture::new();
            let mut item = pull_request_item(state, "dropped", 4);
            item["resolvedAt"] = json!("2026-12-14T09:00:00Z");
            item["runs"] = json!([{"n": 1}]);
            item["order"] = json!(7);
            fixture.put(
                "hub",
                with_items(
                    hub_board(5),
                    json!({"first": {"order": 1}, "deploy-shop-42": item, "last": {"order": 90}}),
                ),
            );
            fixture.hub("hub", LISTENING);

            fixture.request(PULL).expect("queued");

            let board = fixture.load("hub");
            assert_eq!(
                board["items"]["deploy-shop-42"],
                json!({
                    "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42", "url": PULL,
                    "runs": [{"n": 1}], "order": 7, "status": "open", "deployState": "requested",
                    "note": "Requested from the pull request page",
                    "requestedAt": AT, "updatedAt": AT, "requestSeq": 6, "seq": 6,
                }),
                "{state}"
            );
            assert_eq!(
                keys(&board["items"]["deploy-shop-42"]),
                [
                    "kind",
                    "repo",
                    "number",
                    "title",
                    "url",
                    "runs",
                    "order",
                    "status",
                    "deployState",
                    "note",
                    "requestedAt",
                    "updatedAt",
                    "requestSeq",
                    "seq",
                ]
            );
        }
    }

    #[test]
    fn the_most_recent_deployment_is_found_whichever_board_holds_it() {
        let mut fixture = Fixture::new();
        let item = |state: &str, seq| pull_request_item(state, "open", seq);
        fixture.put(
            "a",
            with_items(hub_board(1), json!({"deploy-shop-42": item("failed", 3)})),
        );
        fixture.put(
            "b",
            with_items(hub_board(1), json!({"deploy-shop-42": item("running", 9)})),
        );
        fixture.put(
            "c",
            with_items(
                hub_board(1),
                json!({"deploy-shop-42": {"url": "https://github.com/acmegroup/shop/pull/43", "seq": 20}}),
            ),
        );
        fixture.hub("a", LISTENING);

        let status = fixture
            .desk()
            .status(Some("https://github.com/acmegroup/shop/pull/42?x"), at())
            .expect("found");

        assert_eq!(status.session.as_deref(), Some("b"));
        assert_eq!(status.item.expect("item")["deployState"], "running");
        assert!(status.hub_listening);
    }

    #[test]
    fn a_pull_request_nobody_asked_for_has_no_item() {
        let mut fixture = Fixture::new();
        fixture.put("hub", hub_board(1));
        fixture.hub("hub", BETWEEN);

        let status = fixture.desk().status(Some(PULL), at()).expect("status");

        assert_eq!(
            serde_json::to_value(&status).expect("serializes"),
            json!({"item": null, "session": null, "hubListening": true})
        );
        assert_eq!(
            refused(fixture.desk().status(None, at())),
            Refusal::NotAPullRequest
        );
        assert_eq!(fixture.events(), Vec::<Value>::new());
    }

    #[test]
    fn the_hub_is_the_listening_session_written_to_last() {
        let mut fixture = Fixture::new();
        fixture.put("between-newest", hub_board(30));
        fixture.put("listening-old", hub_board(10));
        fixture.put("listening-new", hub_board(20));
        fixture.put("not-hub", with_items(hub_board(99), json!({})));
        fixture.put(
            "archived",
            json!({"version": 1, "seq": 98, "deliveries": {}, "items": {},
                "session": {"acceptsDeployRequests": true, "archived": true}}),
        );
        fixture.put(
            "plain",
            json!({"version": 1, "seq": 97, "deliveries": {}, "items": {}, "session": {}}),
        );
        fixture.hub("between-newest", BETWEEN);
        fixture.hub("listening-old", LISTENING);
        fixture.hub("listening-new", LISTENING);
        fixture.hub("not-hub", ABSENT);
        fixture.hub("archived", LISTENING);
        fixture.hub("plain", LISTENING);

        let status = fixture.request(PULL).expect("queued");
        assert_eq!(status.session.as_deref(), Some("listening-new"));

        fixture.presence.retain(|(sid, _)| *sid != "listening-new");
        fixture.hub("listening-new", ABSENT);
        let status = fixture
            .request("https://github.com/acmegroup/shop/pull/43")
            .expect("queued");
        assert_eq!(status.session.as_deref(), Some("listening-old"));

        fixture.presence.retain(|(sid, _)| *sid != "listening-old");
        fixture.hub("listening-old", ABSENT);
        let status = fixture
            .request("https://github.com/acmegroup/shop/pull/44")
            .expect("queued");
        assert_eq!(status.session.as_deref(), Some("between-newest"));
    }

    #[test]
    fn equal_boards_are_told_apart_by_their_session_id() {
        let mut fixture = Fixture::new();
        fixture.put("a", hub_board(7));
        fixture.put("b", hub_board(7));
        fixture.hub("a", LISTENING);
        fixture.hub("b", LISTENING);

        let status = fixture.request(PULL).expect("queued");

        assert_eq!(status.session.as_deref(), Some("b"));
    }

    fn stranded_board(deliveries: &Value) -> Value {
        json!({
            "version": 1, "seq": 3, "deliveries": deliveries,
            "session": {"title": "Gone", "acceptsDeployRequests": false},
            "items": {"deploy-shop-42": pull_request_item("requested", "open", 3)},
        })
    }

    #[test]
    fn a_stranded_request_is_withdrawn_and_put_on_the_hub() {
        let mut fixture = Fixture::new();
        fixture.put("gone", stranded_board(&json!({})));
        fixture.put("hub", hub_board(5));
        fixture.hub("hub", LISTENING);

        let status = fixture.request(PULL).expect("queued");

        assert_eq!(status.session.as_deref(), Some("hub"));
        let gone = fixture.load("gone");
        let withdrawn = &gone["items"]["deploy-shop-42"];
        assert_eq!(withdrawn["status"], "dropped");
        assert_eq!(withdrawn["deployState"], "cancelled");
        assert_eq!(
            withdrawn["note"],
            "Taken over by the deploy hub that listens now"
        );
        assert_eq!(withdrawn["resolvedAt"], AT);
        assert_eq!(withdrawn["updatedAt"], AT);
        assert_eq!(withdrawn["requestSeq"], 3);
        assert_eq!(withdrawn["seq"], 6);
        assert_eq!(gone["seq"], 6);
        assert_eq!(
            gone["session"],
            json!({"title": "Gone", "acceptsDeployRequests": false})
        );
        assert_eq!(
            keys(withdrawn),
            [
                "kind",
                "repo",
                "number",
                "title",
                "url",
                "runs",
                "order",
                "status",
                "deployState",
                "note",
                "requestedAt",
                "updatedAt",
                "requestSeq",
                "seq",
                "resolvedAt",
            ]
        );
        let hub = fixture.load("hub");
        assert_eq!(hub["items"]["deploy-shop-42"]["deployState"], "requested");
        assert_eq!(hub["items"]["deploy-shop-42"]["requestSeq"], 7);

        let events = fixture.events();
        assert_eq!(
            events,
            [
                json!({
                    "at": "2026-12-15T10:20:30.000Z", "event": "deploy_request_withdrawn",
                    "session": "gone", "item": "deploy-shop-42", "ref": 3,
                }),
                json!({
                    "at": "2026-12-15T10:20:30.000Z", "event": "deploy_requested", "session": "hub",
                    "item": "deploy-shop-42", "ref": 7, "url": PULL, "outcome": "queued",
                }),
            ]
        );
    }

    #[test]
    fn a_request_a_running_session_can_have_seen_is_kept() {
        let mut fixture = Fixture::new();
        fixture.hub("hub", LISTENING);
        fixture.put("hub", hub_board(5));
        let seen = |key: &str, delivery: Value| stranded_board(&json!({ key: delivery }));
        let reported = seen(
            "deploy-shop-42#request",
            json!({"ref": 3, "count": 1, "watcher": "w", "confirmed": false, "at": 1.0}),
        );
        let shown = seen(
            "deploy-shop-42#request",
            json!({"ref": 3, "count": 0, "watcher": null, "confirmed": false, "at": 0, "shown": true}),
        );
        let _lifeline = fixture.lock_lifeline("gone");

        for board in [reported, shown] {
            fixture.put("gone", board.clone());

            let status = fixture.request(PULL).expect("unchanged");

            assert_eq!(status.session.as_deref(), Some("gone"));
            assert_eq!(fixture.load("gone"), board);
            assert_eq!(
                fixture.events().last().expect("recorded")["outcome"],
                "unchanged"
            );
        }
    }

    #[test]
    fn a_request_a_running_session_cannot_have_seen_is_withdrawn() {
        let mut fixture = Fixture::new();
        fixture.hub("hub", LISTENING);
        fixture.put("hub", hub_board(5));
        fixture.put("gone", stranded_board(&json!({})));
        let _lifeline = fixture.lock_lifeline("gone");

        let status = fixture.request(PULL).expect("queued");

        assert_eq!(status.session.as_deref(), Some("hub"));
        assert_eq!(
            fixture.load("gone")["items"]["deploy-shop-42"]["status"],
            "dropped"
        );
    }

    #[test]
    fn a_request_of_an_ended_session_is_withdrawn_though_it_was_seen() {
        let mut fixture = Fixture::new();
        fixture.hub("hub", LISTENING);
        fixture.put("hub", hub_board(5));
        fixture.put(
            "gone",
            stranded_board(&json!({
                "deploy-shop-42#request": {"ref": 3, "count": 2, "watcher": "w", "confirmed": false, "at": 1.0},
            })),
        );

        fixture.request(PULL).expect("queued");

        assert_eq!(
            fixture.load("gone")["items"]["deploy-shop-42"]["deployState"],
            "cancelled"
        );
    }

    #[test]
    fn a_request_stays_where_it_is_while_no_hub_could_take_it_over() {
        let mut fixture = Fixture::new();
        fixture.put("gone", stranded_board(&json!({})));
        fixture.hub("gone", ABSENT);

        let status = fixture.request(PULL).expect("unchanged");

        assert_eq!(status.session.as_deref(), Some("gone"));
        assert!(!status.hub_listening);
        assert_eq!(
            fixture.load("gone")["items"]["deploy-shop-42"]["status"],
            "open"
        );
    }

    #[test]
    fn a_request_on_a_board_that_still_takes_requests_is_not_stranded() {
        let mut fixture = Fixture::new();
        let mut board = stranded_board(&json!({}));
        board["session"]["acceptsDeployRequests"] = json!(true);
        fixture.put("old", board.clone());
        fixture.put("hub", hub_board(50));
        fixture.hub("old", BETWEEN);
        fixture.hub("hub", LISTENING);

        let status = fixture.request(PULL).expect("unchanged");

        assert_eq!(status.session.as_deref(), Some("old"));
        assert_eq!(fixture.load("old"), board);
    }

    #[test]
    fn a_hub_that_is_only_typed_into_takes_requests_after_those_that_listen() {
        let mut fixture = Fixture::new();
        fixture.put("listening", hub_board(10));
        fixture.put("typed-old", hub_board(20));
        fixture.put("typed-new", hub_board(30));
        fixture.hub("listening", LISTENING);
        fixture.hub("typed-old", TYPED_INTO);
        fixture.hub("typed-new", TYPED_INTO);

        let status = fixture.request(PULL).expect("queued");
        assert_eq!(status.session.as_deref(), Some("listening"));

        fixture.presence.retain(|(sid, _)| *sid != "listening");
        let status = fixture
            .request("https://github.com/acmegroup/shop/pull/43")
            .expect("queued");
        assert_eq!(status.session.as_deref(), Some("typed-new"));
        assert!(status.hub_listening);
    }

    #[test]
    fn a_request_on_a_board_that_is_typed_into_is_not_stranded() {
        let mut fixture = Fixture::new();
        let mut board = stranded_board(&json!({}));
        board["session"]["acceptsDeployRequests"] = json!(true);
        fixture.put("old", board.clone());
        fixture.put("hub", hub_board(50));
        fixture.hub("old", TYPED_INTO);
        fixture.hub("hub", LISTENING);

        let status = fixture.request(PULL).expect("unchanged");

        assert_eq!(status.session.as_deref(), Some("old"));
        assert_eq!(fixture.load("old"), board);
    }

    #[test]
    fn a_request_typed_into_a_running_session_that_cannot_be_reached_any_more_is_kept() {
        let mut fixture = Fixture::new();
        let board = stranded_board(&json!({
            "deploy-shop-42#request": {
                "ref": 3, "count": 0, "confirmed": true, "typed": "sent", "typedAt": 1.0,
            },
        }));
        fixture.put("gone", board.clone());
        fixture.put("hub", hub_board(5));
        fixture.hub("hub", TYPED_INTO);
        let lifeline = fixture.lock_lifeline("gone");

        let status = fixture.request(PULL).expect("unchanged");
        assert_eq!(status.session.as_deref(), Some("gone"));
        assert_eq!(status.item.expect("item")["typed"], "delivered");
        assert_eq!(fixture.load("gone"), board);

        drop(lifeline);
        let status = fixture.request(PULL).expect("queued");
        assert_eq!(status.session.as_deref(), Some("hub"));
    }

    #[test]
    fn a_request_whose_id_the_hub_uses_for_something_else_is_refused_and_changes_no_board() {
        let other_owner = json!("https://github.com/example-org/shop/pull/42");
        for (field, value) in [("url", other_owner), ("kind", json!("action"))] {
            let mut fixture = Fixture::new();
            let mut item = pull_request_item("deploying", "open", 1);
            item[field] = value;
            let hub = with_items(hub_board(5), json!({"deploy-shop-42": item}));
            let stranded = stranded_board(&json!({}));
            fixture.put("hub", hub.clone());
            fixture.put("gone", stranded.clone());
            fixture.hub("hub", LISTENING);

            let refusal = refused(fixture.request(PULL));

            assert_eq!(
                refusal,
                Refusal::IdTaken("deploy-shop-42".into()),
                "{field}"
            );
            assert_eq!(fixture.load("hub"), hub, "{field}");
            assert_eq!(fixture.load("gone"), stranded, "{field}");
            let events = fixture.events();
            assert_eq!(events.len(), 1, "{field}");
            assert_eq!(events[0]["outcome"], "refused", "{field}");
            assert_eq!(events[0]["status"], 409, "{field}");
        }
    }

    #[test]
    fn a_row_without_an_address_gets_that_of_the_request() {
        let mut fixture = Fixture::new();
        let mut item = pull_request_item("failed", "open", 4);
        item.as_object_mut().expect("an object").remove("url");
        fixture.put(
            "hub",
            with_items(hub_board(5), json!({"deploy-shop-42": item})),
        );
        fixture.hub("hub", TYPED_INTO);

        fixture.request(PULL).expect("queued");

        assert_eq!(fixture.load("hub")["items"]["deploy-shop-42"]["url"], PULL);
    }

    #[test]
    fn a_pull_request_that_failed_on_a_stranded_board_is_requested_again_on_the_hub() {
        let mut fixture = Fixture::new();
        let mut board = stranded_board(&json!({}));
        board["items"]["deploy-shop-42"] = pull_request_item("failed", "open", 3);
        fixture.put("gone", board.clone());
        fixture.put("hub", hub_board(5));
        fixture.hub("hub", LISTENING);

        let status = fixture.request(PULL).expect("queued");

        assert_eq!(status.session.as_deref(), Some("hub"));
        assert_eq!(fixture.load("gone"), board);
        assert_eq!(fixture.events().len(), 1);
    }
}
