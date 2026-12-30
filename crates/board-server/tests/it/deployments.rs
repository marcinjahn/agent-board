//! The `deployments` view over HTTP: declaring it, what the accepted hub writes in the deploy queue,
//! and which custom views the board says a session has.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;

use crate::common::deploy_hub::{
    DeployHub, ENTRY, HubDesk, PULL, assert_refused, done, write_board_into,
};
use crate::common::{Harness, Reply};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";

/// What the server answered for a session without views when it knew of none.
const SESSION_WITHOUT_VIEWS: &str = r#"{"archived": false, "updatedAt": "2025-12-15T06:00:00Z", "x-own": [1], "id": "s", "needsYou": 1, "live": false, "controllable": false, "items": [{"kind": "note", "title": "Read me", "status": "open", "order": 1, "seq": 3, "updatedAt": "2025-12-15T06:00:00Z", "id": "n"}, {"kind": "decision", "title": "Which?", "status": "open", "order": 2, "seq": 4, "updatedAt": "2025-12-15T06:00:00Z", "id": "d"}]}"#;

fn board_of(session: &Value, items: &Value) -> Value {
    json!({"version": 1, "seq": 1, "session": session, "items": items, "deliveries": {}})
}

/// A board with session `s`.
fn harness(session: &Value, items: &Value) -> Harness {
    let harness = Harness::new();
    harness.write_board("s", &board_of(session, items));
    harness
}

/// A board that had the rows `items` on the board of session `s` before there was a queue.
fn carried_over(session: &Value, items: &Value) -> HubDesk {
    HubDesk::over(|state| write_board_into(state, "s", &board_of(session, items)))
}

/// The accepted hub `s`, which added [`ENTRY`] in state `queued`.
async fn with_entry() -> (HubDesk, DeployHub) {
    let desk = HubDesk::new();
    let hub = desk.accepted("s").await;
    let added = desk.hub_post(&hub, "", &json!({"url": PULL})).await;
    assert_eq!(
        done(&added),
        json!({"id": ENTRY, "state": "queued", "underWay": false})
    );
    (desk, hub)
}

async fn entry_post(desk: &HubDesk, hub: &DeployHub, operation: &str, body: &Value) -> Reply {
    desk.hub_post(hub, &format!("/{ENTRY}/{operation}"), body)
        .await
}

async fn rows(desk: &HubDesk, hub: &DeployHub) -> Value {
    done(&desk.hub_get(hub, "").await)["rows"].clone()
}

async fn session(harness: &Harness, sid: &str) -> Value {
    harness.get(&format!("/api/sessions/{sid}")).await.json()
}

#[tokio::test]
async fn a_session_declares_that_it_is_a_hub_and_takes_it_back() {
    let desk = HubDesk::new();
    let hub = desk.session("s");

    let declared = done(
        &desk
            .hub_post(&hub, "/hub", &json!({"declared": true}))
            .await,
    );

    assert_eq!(declared["id"], "s");
    assert_eq!(declared["views"], json!(["deployments"]));
    assert_eq!(declared["declaredViews"], json!(["deployments"]));
    assert_eq!(
        desk.board.read_board("s")["session"]["views"],
        json!(["deployments"])
    );
    assert_eq!(desk.deploys().await["hub"]["state"], "declared");

    let taken_back = done(
        &desk
            .hub_post(&hub, "/hub", &json!({"declared": false}))
            .await,
    );

    assert_eq!(taken_back.get("views"), None);
    assert_eq!(taken_back.get("declaredViews"), None);
    assert_eq!(desk.board.read_board("s")["session"]["views"], json!([]));
    assert_eq!(desk.deploys().await["hub"]["state"], "none");
}

#[tokio::test]
async fn a_pull_request_and_a_workflow_run_are_added_and_listed() {
    let (desk, hub) = with_entry().await;

    let run = desk
        .hub_post(&hub, "", &json!({"url": RUN, "title": "Nightly"}))
        .await;

    let run_entry = "deploy-example-org-shop-run-9001";
    assert_eq!(
        done(&run),
        json!({"id": run_entry, "state": "queued", "underWay": false})
    );
    assert_eq!(
        rows(&desk, &hub).await,
        json!([
            {"id": ENTRY, "state": "queued", "finished": false, "endedRuns": 0, "runs": 0,
             "title": "shop#42", "note": ""},
            {"id": run_entry, "state": "queued", "finished": false, "endedRuns": 0, "runs": 0,
             "title": "Nightly", "note": ""},
        ])
    );
}

#[tokio::test]
async fn adding_an_entry_that_is_under_way_leaves_the_queue_as_it_was() {
    let (desk, hub) = with_entry().await;
    desk.hub_does(&hub, "state", &json!({"state": "merging"}))
        .await;
    let before = desk.stored_queue();

    let again = desk
        .hub_post(&hub, "", &json!({"url": PULL, "title": "Other"}))
        .await;

    assert_eq!(
        done(&again),
        json!({"id": ENTRY, "state": "merging", "underWay": true})
    );
    assert_eq!(desk.stored_queue(), before);
}

#[tokio::test]
async fn repositories_of_one_name_are_told_apart() {
    let (desk, hub) = with_entry().await;

    let other = json!({"url": "https://github.com/another-org/shop/pull/42"});
    let added = done(&desk.hub_post(&hub, "", &other).await);

    assert_eq!(added["id"], "deploy-another-org-shop-42");
    assert_eq!(rows(&desk, &hub).await[0]["id"], ENTRY);
}

#[tokio::test]
async fn an_entry_is_moved_on_noted_and_finished() {
    let (desk, hub) = with_entry().await;

    let moved = desk
        .hub_does(
            &hub,
            "state",
            &json!({"state": "needs_you", "note": "Approve the release"}),
        )
        .await;
    assert_eq!(moved["id"], ENTRY);
    assert_eq!(moved["deployState"], "needs_you");
    assert_eq!(moved["status"], "open");
    assert_eq!(moved["note"], "Approve the release");

    let noted = desk.hub_does(&hub, "note", &json!({"note": ""})).await;
    assert_eq!(noted.get("note"), None);

    let finished = desk
        .hub_does(&hub, "state", &json!({"state": "succeeded"}))
        .await;
    assert_eq!(finished["status"], "done");
    assert!(finished["resolvedAt"].is_string(), "{finished}");
    assert_eq!(rows(&desk, &hub).await[0]["finished"], true);
}

#[tokio::test]
async fn a_run_is_added_to_an_entry_and_updated() {
    let (desk, hub) = with_entry().await;

    let added = desk
        .hub_does(
            &hub,
            "run",
            &json!({"url": RUN, "state": "running", "label": "Production", "stage": "build"}),
        )
        .await;
    assert_eq!(
        added["runs"],
        json!([{"url": RUN, "label": "Production", "state": "running", "stage": "build"}])
    );

    let updated = desk
        .hub_does(&hub, "run", &json!({"url": RUN, "state": "succeeded"}))
        .await;
    assert_eq!(
        updated["runs"],
        json!([{"url": RUN, "label": "Production", "state": "succeeded"}])
    );
    let row = &rows(&desk, &hub).await[0];
    assert_eq!((&row["endedRuns"], &row["runs"]), (&json!(1), &json!(1)));
}

#[tokio::test]
async fn a_wrong_value_is_refused_with_a_sentence_and_changes_nothing() {
    let (desk, hub) = with_entry().await;
    let before = desk.stored_queue();
    let [state, run, note, hold] =
        ["state", "run", "note", "hold"].map(|operation| format!("/{ENTRY}/{operation}"));
    let not_deployable = "expected the URL of a GitHub pull request \
        (https://github.com/<owner>/<repo>/pull/<number>) or of a workflow run \
        (https://github.com/<owner>/<repo>/actions/runs/<run id>)";
    let not_a_run = "expected the URL of a workflow run \
        (https://github.com/<owner>/<repo>/actions/runs/<run id>)";
    let row_states = "'needs-you' is not a deployment state; use one of: \
        queued, merging, deploying, needs_you, succeeded, failed, cancelled";
    let run_states = "'waiting-approval' is not a run state; use one of: \
        queued, running, waiting_approval, succeeded, failed, cancelled";
    let running = |key: &str, value: Value| json!({"url": RUN, "state": "running", key: value});

    for (path, body, sentence) in [
        ("/hub", json!({}), "declared must be true or false"),
        (
            "/hub",
            json!({"declared": "yes"}),
            "declared must be true or false",
        ),
        (
            "/hub",
            json!({"declared": true, "notes": "yes"}),
            "notes must be true or false",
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
        (
            &state,
            json!({"state": "needs_you", "question": 1}),
            "question must be a text",
        ),
        (
            &state,
            json!({"state": "merging", "question": "which-gate"}),
            "a question goes with the state needs_you alone",
        ),
        (&run, json!({"state": "running"}), "url must be a text"),
        (&run, json!({"url": PULL, "state": "running"}), not_a_run),
        (
            &run,
            json!({"url": RUN, "state": "waiting-approval"}),
            run_states,
        ),
        (&run, running("label", 1.into()), "label must be a text"),
        (&run, running("stage", 1.into()), "stage must be a text"),
        (&note, json!({}), "note must be a text"),
        (&hold, json!({}), "before must be a text"),
        (
            &hold,
            json!({"before": " "}),
            "say in short words what the deployment is held before",
        ),
    ] {
        let reply = desk.hub_post(&hub, path, &body).await;
        assert_refused(&reply, StatusCode::BAD_REQUEST, sentence);
    }
    assert_eq!(desk.stored_queue(), before);
}

/// Each operation on an entry, with a body it takes.
fn entry_operations() -> [(&'static str, Value); 4] {
    [
        ("state", json!({"state": "merging"})),
        ("run", json!({"url": RUN, "state": "running"})),
        ("note", json!({"note": "Waits"})),
        ("hold", json!({"before": "production"})),
    ]
}

#[tokio::test]
async fn an_unknown_session_is_not_served_and_gets_no_board() {
    let desk = HubDesk::new();
    let hub = desk.accepted("s").await;
    let before = desk.stored_queue();
    let sentence = "this is for the session of this tab alone";
    let elsewhere = "/api/sessions/unknown/deployments";

    let list = desk.as_hub(&hub, Method::GET, elsewhere, None).await;
    assert_refused(&list, StatusCode::FORBIDDEN, sentence);
    let on_entry = entry_operations()
        .map(|(operation, body)| (format!("{elsewhere}/{ENTRY}/{operation}"), body));
    let on_queue = [
        (format!("{elsewhere}/hub"), json!({"declared": true})),
        (elsewhere.to_owned(), json!({"url": PULL})),
    ];
    for (path, body) in on_queue.into_iter().chain(on_entry) {
        let reply = desk.as_hub(&hub, Method::POST, &path, Some(&body)).await;
        assert_refused(&reply, StatusCode::FORBIDDEN, sentence);
    }
    assert!(!desk.board.path("boards/unknown.json").exists());
    assert_eq!(desk.stored_queue(), before);
}

#[tokio::test]
async fn an_unknown_entry_and_an_item_that_is_none_are_not_found() {
    let sentence = format!("no deployment {ENTRY} on this board");
    let note = json!({ENTRY: {"kind": "note", "title": "No row", "status": "open"}});
    for items in [json!({}), note] {
        let desk = HubDesk::new();
        let hub = desk.session_with("s", &items);
        desk.declare(&hub, true).await;
        desk.accept(&hub).await;

        for (operation, body) in entry_operations() {
            let reply = entry_post(&desk, &hub, operation, &body).await;
            assert_refused(&reply, StatusCode::NOT_FOUND, &sentence);
        }
        let shown = desk.hub_get(&hub, &format!("/{ENTRY}")).await;
        assert_refused(&shown, StatusCode::NOT_FOUND, &sentence);
    }
}

#[tokio::test]
async fn a_request_that_moves_on_confirms_its_message() {
    for (state, status) in [("merging", "open"), ("succeeded", "done")] {
        let desk = HubDesk::new();
        drop(desk.board.app.spawn_background());
        let hub = desk.accepted("s").await;
        desk.request_pull().await;
        hub.until_typed_count(1).await;

        let moved = desk.hub_does(&hub, "state", &json!({"state": state})).await;

        assert_eq!(moved["deployState"], state);
        assert_eq!(moved["status"], status);
        assert_eq!(moved.get("pending"), None);
        assert_eq!(moved["typed"], "delivered");
        let entry = desk.entry(ENTRY).await;
        assert_eq!(entry["lines"][0]["state"], "confirmed", "{entry}");
    }
}

#[tokio::test]
async fn an_entry_is_never_written_as_an_item() {
    let desk = HubDesk::new();
    let items = json!({"n": {"kind": "note", "title": "No row", "status": "open"}});
    let hub = desk.session_with("s", &items);
    desk.declare(&hub, true).await;
    desk.accept(&hub).await;
    done(&desk.hub_post(&hub, "", &json!({"url": PULL})).await);
    let before = (desk.board.read_board("s"), desk.stored_queue());

    for (item, body) in [
        ("new", json!({"kind": "deploy", "title": "shop#7"})),
        ("n", json!({"kind": "deploy"})),
        (ENTRY, json!({"kind": "deploy", "deployState": "deploying"})),
        (ENTRY, json!({"note": "Rolling out"})),
        (ENTRY, json!({"kind": "note"})),
    ] {
        let reply = desk
            .board
            .patch(&format!("/api/sessions/s/items/{item}"), &body)
            .await;

        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{item} {body}");
        let error = reply.error();
        assert!(error.contains("`agent-board deployment`"), "{error}");
    }
    assert_eq!((desk.board.read_board("s"), desk.stored_queue()), before);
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
    let row = |status: &str| {
        json!({"deploy-shop-42": {
            "kind": "deploy", "status": status, "title": "Shop", "url": PULL,
        }})
    };
    let hub = json!({"views": ["deployments"]});
    let deployments = || Some(json!(["deployments"]));
    let initiative = || Some(json!(["initiative"]));
    let both = || Some(json!(["initiative", "deployments"]));

    let with_initiative = harness(&json!({}), &json!({}));
    let _place = name_initiative(&with_initiative).await;
    assert_views(&with_initiative, initiative(), initiative()).await;

    let with_declaration = harness(&hub, &json!({}));
    assert_views(&with_declaration, deployments(), deployments()).await;

    let with_entries_only = carried_over(&json!({}), &row("done"));
    assert_views(&with_entries_only.board, deployments(), None).await;

    let with_dropped_entry = carried_over(&json!({}), &row("dropped"));
    assert_views(&with_dropped_entry.board, None, None).await;

    let with_both = carried_over(&hub, &row("open"));
    let _place = name_initiative(&with_both.board).await;
    assert_views(&with_both.board, both(), both()).await;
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
            r#"{{"sessions": [{SESSION_WITHOUT_VIEWS}], "unreadable": [], "moved": {{}}, "starting": [], "images": {{"maxBytes": 5242880, "types": ["image/png", "image/jpeg", "image/gif", "image/webp"]}}, "command": "agent-board"}}"#
        )
    );
}

async fn assert_declares(desk: &HubDesk, sid: &str, declared: Option<Value>) {
    let shown = session(&desk.board, sid).await;
    assert_eq!(shown.get("declaredViews"), declared.as_ref(), "{shown}");
}

#[tokio::test]
async fn a_hub_stays_one_under_each_new_id() {
    let desk = HubDesk::new();
    let mut hub = desk.accepted("s").await;

    for sid in ["second", "third"] {
        hub = desk.clear(hub, sid).await;
        assert_declares(&desk, sid, Some(json!(["deployments"]))).await;
        assert_eq!(desk.deploys().await["hub"]["sid"], sid);
    }
}

#[tokio::test]
async fn a_hub_that_was_taken_back_is_not_carried_to_the_new_id() {
    let desk = HubDesk::new();
    let hub = desk.session("s");
    desk.declare(&hub, true).await;
    let taken_back = json!({"declared": false});
    done(&desk.hub_post(&hub, "/hub", &taken_back).await);

    let _hub = desk.clear(hub, "second").await;

    assert_declares(&desk, "second", None).await;
}

#[tokio::test]
async fn a_session_that_decided_on_the_hub_itself_is_given_no_declaration() {
    let desk = HubDesk::new();
    let hub = desk.session("s");
    desk.declare(&hub, true).await;
    let decided = board_of(&json!({"views": []}), &json!({}));
    desk.board.write_board("second", &decided);

    let _hub = desk.clear(hub, "second").await;

    assert_declares(&desk, "second", None).await;
    assert_declares(&desk, "s", Some(json!(["deployments"]))).await;
}
