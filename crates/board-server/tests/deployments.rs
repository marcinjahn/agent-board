//! The `deployments` view over HTTP: declaring it, writing its rows, and which custom views the
//! board says a session has.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;

use axum::http::StatusCode;
use board_session_host::Size;
use board_session_host::protocol::{self, Hello, Message, Role, SessionInfo, SessionLocation};
use board_session_host::socket_dir::SocketDirectory;
use common::{Harness, Reply};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

const PULL: &str = "https://github.com/example-org/shop/pull/42";
const ROW: &str = "deploy-shop-42";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";

/// What the server answered for a session without views when it knew of none.
const SESSION_WITHOUT_VIEWS: &str = r#"{"title": "Shop", "goal": "Sell", "state": "working", "archived": false, "updatedAt": "2025-12-15T06:00:00Z", "x-own": [1], "id": "s", "needsYou": 1, "unconfirmed": 0, "live": false, "listening": false, "unwatched": false, "controllable": false, "items": [{"kind": "note", "title": "Read me", "status": "open", "order": 1, "seq": 3, "updatedAt": "2025-12-15T06:00:00Z", "id": "n"}, {"kind": "decision", "title": "Which?", "status": "open", "order": 2, "seq": 4, "updatedAt": "2025-12-15T06:00:00Z", "id": "d"}], "displayedTitle": "Shop"}"#;

fn board_of(session: &Value, items: &Value) -> Value {
    json!({"version": 1, "seq": 1, "session": session, "items": items, "deliveries": {}})
}

/// A board with session `s`.
fn harness(session: &Value, items: &Value) -> Harness {
    let harness = Harness::new();
    harness.write_board("s", &board_of(session, items));
    harness
}

/// A board with session `s`, which has the row [`ROW`] in state `queued`.
async fn with_row() -> Harness {
    let harness = harness(&json!({}), &json!({}));
    let added = post(&harness, "", &json!({"url": PULL})).await;
    assert_eq!(added.json(), json!({"id": ROW}));
    harness
}

/// Posts to a path under the deployments of session `s`.
async fn post(harness: &Harness, path: &str, body: &Value) -> Reply {
    harness
        .post(&format!("/api/sessions/s/deployments{path}"), body)
        .await
}

async fn row_post(harness: &Harness, operation: &str, body: &Value) -> Reply {
    post(harness, &format!("/{ROW}/{operation}"), body).await
}

async fn rows(harness: &Harness) -> Value {
    let reply = harness.get("/api/sessions/s/deployments").await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()["rows"].clone()
}

async fn session(harness: &Harness, sid: &str) -> Value {
    harness.get(&format!("/api/sessions/{sid}")).await.json()
}

fn assert_refused(reply: &Reply, status: StatusCode, sentence: &str) {
    assert_eq!(reply.status, status, "{}", reply.text());
    assert_eq!(reply.json(), json!({"error": sentence}));
}

#[tokio::test]
async fn a_session_declares_that_it_is_a_hub_and_takes_it_back() {
    let harness = harness(&json!({"title": "Hub"}), &json!({}));

    let declared = post(&harness, "/hub", &json!({"declared": true})).await;

    assert_eq!(declared.status, StatusCode::OK);
    assert_eq!(declared.json()["id"], "s");
    assert_eq!(declared.json()["views"], json!(["deployments"]));
    assert_eq!(declared.json()["declaredViews"], json!(["deployments"]));
    assert_eq!(
        harness.read_board("s")["session"]["views"],
        json!(["deployments"])
    );

    let taken_back = post(&harness, "/hub", &json!({"declared": false})).await;

    assert_eq!(taken_back.status, StatusCode::OK);
    assert_eq!(taken_back.json().get("views"), None);
    assert_eq!(taken_back.json().get("declaredViews"), None);
    assert_eq!(harness.read_board("s")["session"]["views"], json!([]));
}

#[tokio::test]
async fn taking_back_the_hub_also_takes_back_the_old_field() {
    let harness = harness(&json!({"acceptsDeployRequests": true}), &json!({}));
    assert_eq!(
        session(&harness, "s").await["declaredViews"],
        json!(["deployments"])
    );

    post(&harness, "/hub", &json!({"declared": false})).await;

    let shown = session(&harness, "s").await;
    assert_eq!(shown.get("declaredViews"), None);
    assert_eq!(shown.get("acceptsDeployRequests"), None);
}

#[tokio::test]
async fn the_old_field_declares_the_hub_and_takes_it_back_however_it_was_declared() {
    let harness = harness(&json!({}), &json!({}));
    let on = json!({"acceptsDeployRequests": true});
    let off = json!({"acceptsDeployRequests": false});

    let declared = harness.patch("/api/sessions/s", &on).await.json();
    assert_eq!(declared["declaredViews"], json!(["deployments"]));
    assert_eq!(declared["acceptsDeployRequests"], true);

    post(&harness, "/hub", &json!({"declared": true})).await;
    let taken_back = harness.patch("/api/sessions/s", &off).await.json();
    assert_eq!(taken_back.get("declaredViews"), None);
    assert_eq!(taken_back["acceptsDeployRequests"], false);
}

#[tokio::test]
async fn a_pull_request_and_a_workflow_run_are_added_and_listed() {
    let harness = with_row().await;

    let run = post(&harness, "", &json!({"url": RUN, "title": "Nightly"})).await;

    assert_eq!(run.status, StatusCode::OK);
    assert_eq!(run.json(), json!({"id": "deploy-shop-run-9001"}));
    assert_eq!(
        rows(&harness).await,
        json!([
            {"id": ROW, "state": "queued", "finished": false, "endedRuns": 0, "runs": 0,
             "title": "shop#42", "note": ""},
            {"id": "deploy-shop-run-9001", "state": "queued", "finished": false, "endedRuns": 0,
             "runs": 0, "title": "Nightly", "note": ""},
        ])
    );
}

#[tokio::test]
async fn adding_a_row_that_is_under_way_leaves_the_board_as_it_was() {
    let harness = with_row().await;
    let before = harness.read_board("s");

    let again = post(&harness, "", &json!({"url": PULL, "title": "Other"})).await;

    assert_eq!(again.json(), json!({"id": ROW}));
    assert_eq!(harness.read_board("s"), before);
}

#[tokio::test]
async fn an_id_used_for_another_address_is_a_conflict() {
    let harness = with_row().await;

    let other = json!({"url": "https://github.com/another-org/shop/pull/42"});

    assert_refused(
        &post(&harness, "", &other).await,
        StatusCode::CONFLICT,
        "deploy-shop-42 is already used for another address on this board",
    );
}

#[tokio::test]
async fn a_row_is_moved_on_noted_and_finished() {
    let harness = with_row().await;

    let moved = row_post(
        &harness,
        "state",
        &json!({"state": "needs_you", "note": "Approve the release"}),
    )
    .await;
    assert_eq!(moved.status, StatusCode::OK);
    let moved = moved.json();
    assert_eq!(moved["id"], ROW);
    assert_eq!(moved["deployState"], "needs_you");
    assert_eq!(moved["status"], "open");
    assert_eq!(moved["note"], "Approve the release");

    let noted = row_post(&harness, "note", &json!({"note": ""})).await;
    assert_eq!(noted.status, StatusCode::OK);
    assert_eq!(noted.json().get("note"), None);

    let finished = row_post(&harness, "state", &json!({"state": "succeeded"})).await;
    let finished = finished.json();
    assert_eq!(finished["status"], "done");
    assert!(finished["resolvedAt"].is_string(), "{finished}");
    assert_eq!(rows(&harness).await[0]["finished"], true);
}

#[tokio::test]
async fn a_run_is_added_to_a_row_and_updated() {
    let harness = with_row().await;

    let added = row_post(
        &harness,
        "run",
        &json!({"url": RUN, "state": "running", "label": "Production", "stage": "build"}),
    )
    .await;
    assert_eq!(added.status, StatusCode::OK);
    assert_eq!(
        added.json()["runs"],
        json!([{"url": RUN, "label": "Production", "state": "running", "stage": "build"}])
    );

    let updated = row_post(&harness, "run", &json!({"url": RUN, "state": "succeeded"})).await;
    assert_eq!(
        updated.json()["runs"],
        json!([{"url": RUN, "label": "Production", "state": "succeeded"}])
    );
    let row = &rows(&harness).await[0];
    assert_eq!((&row["endedRuns"], &row["runs"]), (&json!(1), &json!(1)));
}

#[tokio::test]
async fn a_wrong_value_is_refused_with_a_sentence_and_changes_nothing() {
    let harness = with_row().await;
    let before = harness.read_board("s");
    let state = format!("/{ROW}/state");
    let run = format!("/{ROW}/run");
    let note = format!("/{ROW}/note");
    let not_deployable = "expected the URL of a GitHub pull request \
        (https://github.com/<owner>/<repo>/pull/<number>) or of a workflow run \
        (https://github.com/<owner>/<repo>/actions/runs/<run id>)";
    let not_a_run = "expected the URL of a workflow run \
        (https://github.com/<owner>/<repo>/actions/runs/<run id>)";
    let row_states = "'needs-you' is not a deployment state; use one of: \
        queued, merging, deploying, needs_you, succeeded, failed, cancelled";
    let run_states = "'waiting-approval' is not a run state; use one of: \
        queued, running, waiting_approval, succeeded, failed, cancelled";

    for (path, body, sentence) in [
        ("/hub", json!({}), "declared must be true or false"),
        (
            "/hub",
            json!({"declared": "yes"}),
            "declared must be true or false",
        ),
        ("", json!({}), "url must be a text"),
        (
            "",
            json!({"url": "https://example.com/shop"}),
            not_deployable,
        ),
        ("", json!({"url": PULL, "title": 7}), "title must be a text"),
        (&state, json!({}), "state must be a text"),
        (&state, json!({"state": "needs-you"}), row_states),
        (
            &state,
            json!({"state": "failed", "note": ["x"]}),
            "note must be a text",
        ),
        (&run, json!({"state": "running"}), "url must be a text"),
        (&run, json!({"url": PULL, "state": "running"}), not_a_run),
        (
            &run,
            json!({"url": RUN, "state": "waiting-approval"}),
            run_states,
        ),
        (
            &run,
            json!({"url": RUN, "state": "running", "label": 1}),
            "label must be a text",
        ),
        (
            &run,
            json!({"url": RUN, "state": "running", "stage": 1}),
            "stage must be a text",
        ),
        (&note, json!({}), "note must be a text"),
    ] {
        let reply = post(&harness, path, &body).await;
        assert_refused(&reply, StatusCode::BAD_REQUEST, sentence);
    }
    assert_eq!(harness.read_board("s"), before);
}

/// Each operation on a row, with a body it takes.
fn row_operations() -> [(&'static str, Value); 3] {
    [
        ("state", json!({"state": "merging"})),
        ("run", json!({"url": RUN, "state": "running"})),
        ("note", json!({"note": "Waits"})),
    ]
}

#[tokio::test]
async fn an_unknown_session_is_not_found() {
    let harness = Harness::new();
    let sentence = "session s has no board yet; create it with `session-board session`";

    let list = harness.get("/api/sessions/s/deployments").await;
    assert_refused(&list, StatusCode::NOT_FOUND, sentence);
    for (path, body) in [
        ("/hub", json!({"declared": true})),
        ("", json!({"url": PULL})),
    ] {
        let reply = post(&harness, path, &body).await;
        assert_refused(&reply, StatusCode::NOT_FOUND, sentence);
    }
    for (operation, body) in row_operations() {
        let reply = row_post(&harness, operation, &body).await;
        assert_refused(&reply, StatusCode::NOT_FOUND, sentence);
    }
    assert!(!harness.path("boards/s.json").exists());
}

#[tokio::test]
async fn an_unknown_row_and_an_item_that_is_no_row_are_not_found() {
    let items = json!({ROW: {"kind": "note", "title": "No row", "status": "open"}});
    for harness in [harness(&json!({}), &json!({})), harness(&json!({}), &items)] {
        for (operation, body) in row_operations() {
            let reply = row_post(&harness, operation, &body).await;
            assert_refused(
                &reply,
                StatusCode::NOT_FOUND,
                "no deployment deploy-shop-42 on this board",
            );
        }
    }
}

/// The document without the times and numbers of its writes, which differ from run to run.
fn without_stamps(mut document: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                for key in ["at", "updatedAt", "resolvedAt"] {
                    if let Some(stamp) = fields.get_mut(key) {
                        assert!(stamp.is_string(), "{key}: {stamp}");
                        *stamp = "stamp".into();
                    }
                }
                fields.values_mut().for_each(strip);
            }
            Value::Array(values) => values.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut document);
    document
}

#[tokio::test]
async fn a_requested_row_moves_on_alike_by_an_operation_and_by_an_item_write() {
    let requested = json!({ROW: {
        "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42", "url": PULL,
        "deployState": "requested", "status": "open", "runs": [], "order": 1, "requestSeq": 1,
    }});
    for (state, status) in [("merging", "open"), ("succeeded", "done")] {
        let by_operation = harness(&json!({}), &requested);
        let by_item_write = harness(&json!({}), &requested);

        let operation = row_post(&by_operation, "state", &json!({"state": state})).await;
        let write = by_item_write
            .patch(
                &format!("/api/sessions/s/items/{ROW}"),
                &json!({"deployState": state, "status": status}),
            )
            .await;

        assert_eq!(
            without_stamps(operation.json()),
            without_stamps(write.json())
        );
        assert_eq!(
            without_stamps(by_operation.read_board("s")),
            without_stamps(by_item_write.read_board("s"))
        );
        let events = without_stamps(by_operation.events().into());
        assert_eq!(events[0]["event"], "confirmed", "{events}");
        assert_eq!(events, without_stamps(by_item_write.events().into()));
    }
}

#[tokio::test]
async fn an_item_write_between_two_operations_changes_the_same_row() {
    let harness = with_row().await;
    row_post(
        &harness,
        "run",
        &json!({"url": RUN, "state": "running", "label": "Production"}),
    )
    .await;

    let written = harness
        .patch(
            &format!("/api/sessions/s/items/{ROW}"),
            &json!({"kind": "deploy", "deployState": "deploying", "note": "Rolling out"}),
        )
        .await;
    assert_eq!(written.status, StatusCode::OK);
    let last = row_post(&harness, "run", &json!({"url": RUN, "state": "succeeded"})).await;

    let row = last.json();
    assert_eq!(row["deployState"], "deploying");
    assert_eq!(row["note"], "Rolling out");
    assert_eq!(
        row["runs"],
        json!([{"url": RUN, "label": "Production", "state": "succeeded"}])
    );
    assert!(row["seq"].as_i64() > written.json()["seq"].as_i64());
    let board = harness.read_board("s");
    assert_eq!(board["items"].as_object().expect("the items").len(), 1);
}

/// Makes an initiative with one phase and has session `s` name it.
async fn name_initiative(harness: &Harness) -> TempDir {
    let place = tempfile::tempdir().expect("a directory for the initiative");
    let phases = json!({"initiative": "walk", "phases": [{"id": 1, "title": "One", "dir": "one"}]});
    fs::write(place.path().join("PHASES.json"), phases.to_string()).expect("the phases");
    let named = harness
        .post(
            "/api/sessions/s/initiative",
            &json!({"directory": place.path()}),
        )
        .await;
    assert_eq!(named.status, StatusCode::OK, "{}", named.text());
    place
}

/// Checks the lists `views` and `declaredViews` of session `s` in both replies that show it.
async fn assert_views(harness: &Harness, views: Option<Value>, declared: Option<Value>) {
    let polled = harness.get("/api/board").await.json()["sessions"][0].clone();
    for shown in [polled, session(harness, "s").await] {
        assert_eq!(shown.get("views"), views.as_ref(), "{shown}");
        assert_eq!(shown.get("declaredViews"), declared.as_ref(), "{shown}");
    }
}

#[tokio::test]
async fn a_session_shows_the_views_to_draw_and_those_it_declared() {
    let row = |status: &str| json!({ROW: {"kind": "deploy", "status": status, "title": "Shop"}});
    let hub = json!({"views": ["deployments"]});
    let deployments = || Some(json!(["deployments"]));
    let initiative = || Some(json!(["initiative"]));
    let both = || Some(json!(["initiative", "deployments"]));

    let with_initiative = harness(&json!({}), &json!({}));
    let _place = name_initiative(&with_initiative).await;
    assert_views(&with_initiative, initiative(), initiative()).await;

    let with_declaration = harness(&hub, &json!({}));
    assert_views(&with_declaration, deployments(), deployments()).await;

    let with_rows_only = harness(&json!({}), &row("done"));
    assert_views(&with_rows_only, deployments(), None).await;

    let with_dropped_row = harness(&json!({}), &row("dropped"));
    assert_views(&with_dropped_row, None, None).await;

    let with_both = harness(&hub, &row("open"));
    let _place = name_initiative(&with_both).await;
    assert_views(&with_both, both(), both()).await;
}

#[tokio::test]
async fn a_stored_list_is_never_shown_as_it_is() {
    let harness = harness(
        &json!({"views": ["unknown", 7], "declaredViews": ["unknown"]}),
        &json!({}),
    );

    assert_views(&harness, None, None).await;
}

#[tokio::test]
async fn a_session_without_views_is_sent_as_it_was_before_there_were_any() {
    let harness = Harness::new();
    harness.write_board_text(
        "s",
        r#"{"version": 1, "seq": 4, "session": {"title": "Shop", "goal": "Sell", "state": "working", "archived": false, "updatedAt": "2025-12-15T06:00:00Z", "x-own": [1]}, "items": {"n": {"kind": "note", "title": "Read me", "status": "open", "order": 1, "seq": 3, "updatedAt": "2025-12-15T06:00:00Z"}, "d": {"kind": "decision", "title": "Which?", "status": "open", "order": 2, "seq": 4, "updatedAt": "2025-12-15T06:00:00Z"}}, "deliveries": {}}"#,
    );

    let one = harness.get("/api/sessions/s").await;
    let polled = harness.get("/api/board").await;

    assert_eq!(one.text(), SESSION_WITHOUT_VIEWS);
    assert_eq!(
        polled.text(),
        format!(
            r#"{{"sessions": [{SESSION_WITHOUT_VIEWS}], "unreadable": [], "moved": {{}}, "starting": [], "images": {{"maxBytes": 5242880, "types": ["image/png", "image/jpeg", "image/gif", "image/webp"]}}, "closesDecisions": true}}"#
        )
    );
}

#[tokio::test]
async fn a_patch_of_a_session_sets_neither_list() {
    let harness = harness(&json!({"title": "Shop"}), &json!({}));
    let lists = json!({"views": ["deployments"], "declaredViews": ["deployments"], "goal": "Sell"});

    let patched = harness.patch("/api/sessions/s", &lists).await;

    assert_eq!(patched.status, StatusCode::OK);
    assert_eq!(patched.json()["goal"], "Sell");
    assert_views(&harness, None, None).await;
    let stored = harness.read_board("s")["session"].clone();
    assert_eq!(stored.get("views"), None);
    assert_eq!(stored.get("declaredViews"), None);
}

/// A board that finds a stand-in session host, whose program is this test.
struct Hosted {
    board: Harness,
    host: JoinHandle<()>,
    _sockets: TempDir,
}

impl Hosted {
    /// The board with session `s` running under the session host.
    async fn running(session: &Value) -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let info = SessionInfo {
            name: "work".to_owned(),
            location: SessionLocation::Cage,
            directory: "/work".to_owned(),
            program_pid: std::process::id(),
            session_host_pids: vec![1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: false,
        };
        let name = info.name.parse().expect("a session name");
        let socket = SocketDirectory::new(path.clone()).socket_path(&name);
        let listener = UnixListener::bind(socket).expect("a socket");
        let host = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                    .await
                    .expect("a handshake");
                protocol::write_message(&mut stream, &Message::SessionInfo(info.clone()))
                    .await
                    .expect("the session information is sent");
            }
        });
        let hosted = Self {
            board: Harness::with_config(|config| config.control_sockets = Some(path)),
            host,
            _sockets: sockets,
        };
        hosted
            .board
            .write_board("s", &board_of(session, &json!({})));
        hosted.goes_on_as("s").await;
        hosted
    }

    /// Reports the session that runs under the session host as `sid`.
    async fn goes_on_as(&self, sid: &str) {
        let reply = self
            .board
            .post(
                &format!("/api/sessions/{sid}/registration"),
                &json!({"hostPid": std::process::id(), "cwd": "/work"}),
            )
            .await;
        assert_eq!(reply.json(), json!({"controllable": true}));
    }

    async fn assert_declares(&self, sid: &str, declared: Option<Value>) {
        let shown = session(&self.board, sid).await;
        assert_eq!(shown.get("declaredViews"), declared.as_ref(), "{shown}");
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.host.abort();
    }
}

#[tokio::test]
async fn a_hub_stays_one_under_each_new_id() {
    let hosted = Hosted::running(&json!({"title": "Hub"})).await;
    post(&hosted.board, "/hub", &json!({"declared": true})).await;

    for sid in ["second", "third"] {
        hosted.goes_on_as(sid).await;
        hosted
            .assert_declares(sid, Some(json!(["deployments"])))
            .await;
    }
}

#[tokio::test]
async fn a_hub_that_was_taken_back_is_not_carried_to_the_new_id() {
    let hosted = Hosted::running(&json!({"title": "Hub"})).await;
    post(&hosted.board, "/hub", &json!({"declared": true})).await;
    post(&hosted.board, "/hub", &json!({"declared": false})).await;

    hosted.goes_on_as("second").await;

    hosted.assert_declares("second", None).await;
}

#[tokio::test]
async fn a_session_that_decided_on_the_hub_itself_is_given_no_declaration() {
    for decided in [
        json!({"views": []}),
        json!({"acceptsDeployRequests": false}),
    ] {
        let hosted = Hosted::running(&json!({"views": ["deployments"]})).await;
        hosted
            .board
            .write_board("second", &board_of(&decided, &json!({})));

        hosted.goes_on_as("second").await;

        hosted.assert_declares("second", None).await;
        hosted
            .assert_declares("s", Some(json!(["deployments"])))
            .await;
    }
}

#[tokio::test]
async fn a_hub_declared_by_the_old_field_stays_one_and_the_old_field_takes_it_back() {
    let hosted = Hosted::running(&json!({"acceptsDeployRequests": true})).await;

    hosted.goes_on_as("second").await;

    hosted
        .assert_declares("second", Some(json!(["deployments"])))
        .await;
    let stored = hosted.board.read_board("second")["session"].clone();
    assert_eq!(stored["views"], json!(["deployments"]));
    assert_eq!(stored.get("acceptsDeployRequests"), None);

    let off = json!({"acceptsDeployRequests": false});
    hosted.board.patch("/api/sessions/second", &off).await;
    hosted.assert_declares("second", None).await;
    hosted.goes_on_as("third").await;
    hosted.assert_declares("third", None).await;
}
