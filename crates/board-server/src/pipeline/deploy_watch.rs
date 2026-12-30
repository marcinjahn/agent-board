//! `GET /api/sessions/<sid>/pull-deployments`, as a session that waits for pull requests asks it.
//! It is the one route that reads other sessions' boards for a session.
//!
//! No assertion message holds a key: a failed test must not print one.

use std::fs::File;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, HOST};
use board_core::board::{Board, Link};
use board_core::store::{BOARD_VERSION, Store};
use board_session_host::secret::SessionKey;
use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Value, json};

use super::handle;
use crate::caller::OwnersChannel;
use crate::session_keys::tests::Host;
use crate::start::StartTimings;
use crate::starting_fixture::{Fixture, hold_lifeline};

const PULL: &str = "https://github.com/example-org/shop/pull/12";
const OTHER_PULL: &str = "https://github.com/example-org/shop/pull/13";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/901";
const ROUTE: &str = "GET /api/sessions/<sid>/pull-deployments";

/// The board of another session, which says that it is a deploy hub. The deploy queue is made from
/// such boards when the server starts.
struct OtherBoard {
    sid: &'static str,
    is_running: bool,
    items: Value,
}

impl OtherBoard {
    fn board(&self) -> Board {
        let mut board = Board::from_value(json!({
            "version": BOARD_VERSION,
            "session": {"title": "secret title", "archived": false, "views": ["deployments"]},
            "items": self.items,
            "deliveries": {},
        }))
        .unwrap();
        board.set_link(&Link {
            name: self.sid.to_owned(),
            program_pid: 1,
            location: "host".to_owned(),
            cwd: "/work/secret".to_owned(),
            takes_deliveries: true,
        });
        board
    }
}

/// The session `mine`, whose tab is linked to the session host that holds `key`.
struct Waiting {
    fixture: Fixture,
    key: SessionKey,
    _host: Host,
    _lifelines: Vec<File>,
}

impl Waiting {
    fn new() -> Self {
        Self::beside(&[])
    }

    /// With the boards of `others` there before the server starts.
    fn beside(others: &[OtherBoard]) -> Self {
        let mut lifelines = Vec::new();
        let fixture = Fixture::configured(StartTimings::default(), |config| {
            let store = Store::new(&config.state_dir);
            for other in others {
                store.save(other.sid, &other.board()).unwrap();
                if other.is_running {
                    lifelines.push(hold_lifeline(&store, other.sid));
                }
            }
        });
        let key = SessionKey::random().unwrap();
        let directory = SocketDirectory::new(fixture.sockets.path().to_owned());
        let host = Host::holding(&directory, "app", key.digest());
        fixture.link_board_to_app("mine");
        Self {
            fixture,
            key,
            _host: host,
            _lifelines: lifelines,
        }
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.key.expose())
    }

    /// The server's answer to a request for the tab `sid` about `pulls`.
    async fn ask_as(
        &self,
        sid: &str,
        pulls: &str,
        authorization: Option<&str>,
        on_owners_channel: bool,
    ) -> (StatusCode, Value) {
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("pulls", pulls)
            .finish();
        let mut request = Request::builder()
            .uri(format!("/api/sessions/{sid}/pull-deployments?{query}"))
            .header(HOST, "127.0.0.1:7433");
        if let Some(authorization) = authorization {
            request = request.header(AUTHORIZATION, authorization);
        }
        let mut request = request.body(Body::empty()).unwrap();
        if on_owners_channel {
            request.extensions_mut().insert(OwnersChannel);
        }
        let response = handle(State(self.fixture.app.clone()), request).await;
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    async fn ask(&self, pulls: &str) -> (StatusCode, Value) {
        self.ask_as("mine", pulls, Some(&self.bearer()), false)
            .await
    }
}

fn row(url: &str, seq: u32, state: &str) -> Value {
    json!({"kind": "deploy", "url": url, "seq": seq, "deployState": state, "status": "open"})
}

#[tokio::test]
async fn deploy_watch_is_told_the_asked_rows_and_nothing_else_of_any_board() {
    let waiting = Waiting::beside(&[OtherBoard {
        sid: "hub",
        is_running: true,
        items: json!({
            "deploy-shop-12": {
                "kind": "deploy", "url": PULL, "seq": 9, "deployState": "deploying",
                "status": "open", "title": "shop#12", "note": "Waits for a review",
                "repo": "shop", "number": 12, "order": 1, "requestSeq": 4,
                "runs": [{"url": RUN, "state": "running", "label": "build", "stage": "tests"}],
            },
            "deploy-shop-99": row("https://github.com/example-org/shop/pull/99", 30, "queued"),
            "secret-item": {"kind": "action", "title": "secret item", "status": "open", "seq": 31},
            // Of the pull request, but no row of its deployment.
            "pr": {"kind": "pr", "url": PULL, "title": "secret pr", "status": "open", "seq": 40},
        }),
    }]);

    let answer = waiting.ask(PULL).await;

    assert_eq!(
        answer,
        (
            StatusCode::OK,
            json!({"pulls": [{"pull": PULL, "row": {
                "url": PULL,
                "deployState": "deploying",
                "title": "shop#12",
                "note": "Waits for a review",
                "runs": [{"url": RUN}],
                "hubLive": true,
            }}]})
        )
    );
}

#[tokio::test]
async fn deploy_watch_gets_the_row_written_last_of_all_boards_in_the_order_it_asked() {
    let waiting = Waiting::beside(&[
        OtherBoard {
            sid: "old-hub",
            is_running: false,
            items: json!({"deploy-shop-12": row(PULL, 5, "failed")}),
        },
        OtherBoard {
            sid: "hub",
            is_running: false,
            items: json!({"deploy-shop-12": row(PULL, 9, "cancelled")}),
        },
    ]);
    let unknown = "https://github.com/another-example-owner/shop/pull/1";
    let other_letters = "https://github.com/Example-Org/Shop/pull/12/files";

    let answer = waiting.ask(&format!("{unknown} {other_letters}")).await;

    assert_eq!(
        answer,
        (
            StatusCode::OK,
            json!({"pulls": [
                {"pull": unknown, "row": null},
                {"pull": "https://github.com/Example-Org/Shop/pull/12", "row": {
                    "url": PULL, "deployState": "cancelled", "title": "shop#12", "runs": [],
                    "hubLive": false,
                }},
            ]})
        )
    );
}

#[tokio::test]
async fn deploy_watch_is_refused_without_the_session_key_of_the_tab() {
    let waiting = Waiting::beside(&[OtherBoard {
        sid: "theirs",
        is_running: false,
        items: json!({"deploy-shop-12": row(PULL, 1, "queued")}),
    }]);
    let own = waiting.bearer();
    let dead = format!("Bearer {}", SessionKey::random().unwrap().expose());

    for (case, sid, authorization, on_owners_channel, status, message) in [
        (
            "no credential",
            "mine",
            None,
            false,
            StatusCode::UNAUTHORIZED,
            "this needs the session key of a session",
        ),
        (
            "the owner's channel",
            "mine",
            None,
            true,
            StatusCode::FORBIDDEN,
            "this is for a paired device only",
        ),
        (
            "another session's tab",
            "theirs",
            Some(own.as_str()),
            false,
            StatusCode::FORBIDDEN,
            "this is for the session of this tab alone",
        ),
        (
            "a tab without a board",
            "nobody",
            Some(own.as_str()),
            false,
            StatusCode::FORBIDDEN,
            "this is for the session of this tab alone",
        ),
        (
            "a dead key",
            "mine",
            Some(dead.as_str()),
            false,
            StatusCode::FORBIDDEN,
            "this session key is of no session that runs",
        ),
    ] {
        let answer = waiting
            .ask_as(sid, PULL, authorization, on_owners_channel)
            .await;

        assert_eq!(answer, (status, json!({"error": message})), "{case}");
    }
}

#[tokio::test]
async fn deploy_watch_gets_a_clear_error_for_what_is_no_pull_request_or_too_many() {
    let waiting = Waiting::new();
    let many = |count: u32| {
        (1..=count)
            .map(|number| format!("https://github.com/example-org/shop/pull/{number}"))
            .collect::<Vec<_>>()
            .join(" ")
    };

    for (pulls, message) in [
        (String::new(), "name at least one pull request"),
        (many(51), "name at most 50 pull requests at once"),
        (
            format!("{PULL} example-org/shop#13"),
            "not the URL of a GitHub pull request: example-org/shop#13",
        ),
        (
            RUN.to_owned(),
            "not the URL of a GitHub pull request: \
             https://github.com/example-org/shop/actions/runs/901",
        ),
    ] {
        let answer = waiting.ask(&pulls).await;

        assert_eq!(answer, (StatusCode::BAD_REQUEST, json!({"error": message})));
    }
    let (status, reply) = waiting.ask(&many(50)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["pulls"].as_array().unwrap().len(), 50);
}

#[tokio::test]
async fn deploy_watch_appears_in_the_record_of_callers() {
    let waiting = Waiting::beside(&[OtherBoard {
        sid: "theirs",
        is_running: false,
        items: json!({}),
    }]);
    waiting.ask(OTHER_PULL).await;
    waiting
        .ask_as("theirs", OTHER_PULL, Some(&waiting.bearer()), false)
        .await;

    // A session key is counted once its session host has been asked, after the request.
    let mut rows = Vec::new();
    for _ in 0..500 {
        let report = waiting.fixture.app.callers.report();
        rows = report["rows"].as_array().unwrap().clone();
        if rows.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let mut refused: Vec<(&str, &str)> = rows
        .iter()
        .map(|row| {
            (
                row["route"].as_str().unwrap(),
                row["refused"].as_str().unwrap(),
            )
        })
        .collect();
    refused.sort_unstable();
    assert_eq!(refused, [(ROUTE, "no"), (ROUTE, "yes, another's tab")]);
}
