//! The deploy queue between its owner and the hub over HTTP: what each of them may do, what is typed
//! into the hub and when, and what the board tells of it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::time::Duration;

use crate::common::deploy_hub::{
    DeployHub, ENTRY, HubDesk, Keys, PULL, assert_refused, done, mark_of, running_board, until,
    without_marks, write_board_into,
};
use crate::common::{capture_logs, logged};
use axum::http::{Method, StatusCode};
use board_core::private_directory::PrivateDirectory;
use serde_json::{Value, json};

const OTHER_PULL: &str = "https://github.com/example-org/depot/pull/7";
const REQUESTED: &str = "Board: deploy requested: https://github.com/example-org/shop/pull/42 (deployment deploy-example-org-shop-42)";
const OTHER_REQUESTED: &str = "Board: deploy requested: https://github.com/example-org/depot/pull/7 (deployment deploy-example-org-depot-7)";
/// The id that a row for [`PULL`] had on a board.
const CARRIED: &str = "deploy-shop-42";
const STATUS: &str = "/api/deploy-requests?url=https://github.com/example-org/shop/pull/42";

const NOT_ACCEPTED: &str = "only the accepted deploy hub can do this; a session that said it is \
    the hub waits until the owner presses \"Accept\" on the Deploys place of the board";
const KEYLESS: &str = "This hub has no key of its own; start a fresh one";
const READS_NO_NOTES: &str = "This hub does not read notes. Deploy without the note, or start a \
    hub whose skill reads them.";

fn requested_row() -> Value {
    json!({
        "kind": "deploy", "status": "open", "title": "Add a cart", "deployState": "requested",
        "url": PULL, "order": 1, "seq": 4, "requestSeq": 4,
    })
}

/// A session that ran as the hub, with a requested row, while the server was updated.
fn updated_under_a_hub(deliveries: &Value, keys: Keys) -> (HubDesk, DeployHub) {
    let desk = HubDesk::new();
    let mut board = running_board("hub", &json!({CARRIED: requested_row()}));
    board["session"]["views"] = json!(["deployments"]);
    board["deliveries"] = deliveries.clone();
    desk.board.write_board("hub", &board);
    let hub = desk.run("hub", keys);
    (desk.restarted(), hub)
}

/// The session `sid` as the board shows it.
async fn shown(desk: &HubDesk, sid: &str) -> Value {
    done(&desk.board.get("/api/board").await)["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .find(|session| session["id"] == sid)
        .cloned()
        .expect("the session")
}

/// The queue in short as the board's answer has it, without its stamp.
async fn summary(desk: &HubDesk) -> Value {
    let mut summary = done(&desk.board.get("/api/board").await)["deploys"].clone();
    if let Some(summary) = summary.as_object_mut() {
        assert!(summary.remove("stamp").is_some(), "{summary:?}");
    }
    summary
}

#[tokio::test]
async fn a_request_is_typed_once_after_the_users_inputs_and_its_mark_confirms_it() {
    let desk = HubDesk::new();
    let answered = json!({"due": {
        "kind": "decision", "status": "open", "title": "Due",
        "user": {"answer": "A", "at": "2025-12-15T10:00:00Z", "seq": 7},
    }});
    // A server that stops types nothing, so both are due when the next one starts.
    desk.board.app.shutdown().cancel();
    let hub = desk.session_with("hub", &answered);
    desk.declare(&hub, true).await;
    desk.accept(&hub).await;
    desk.request_pull().await;
    let desk = desk.restarted();
    drop(desk.board.app.spawn_background());

    let typed = hub.until_typed_count(2).await;

    assert_eq!(
        typed[0],
        "Board: my answer to \"Due\" (item due): A [[board:hub-7]]"
    );
    assert_eq!(without_marks(&typed)[1], REQUESTED);
    let number = &desk.board.read_board("hub")["seq"];
    assert_eq!(mark_of(&typed[1]), format!("[[board:hub-{number}]]"));
    let item = done(&desk.board.get(STATUS).await)["item"].clone();
    assert_eq!(item["typed"], "sending");

    desk.prompt(&hub, &[mark_of(&typed[1])]).await;

    let item = done(&desk.board.get(STATUS).await)["item"].clone();
    assert_eq!(item["typed"], "delivered");
    assert_eq!(item.get("pending"), None);
    assert_eq!(item["status"], "open");
    assert_eq!(item["deployState"], "requested");
    assert_eq!(hub.typed(), typed);
}

#[tokio::test]
async fn a_second_request_for_a_deployment_under_way_types_nothing() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    let before = done(&desk.board.get(STATUS).await);
    assert_eq!(before["hubListening"], true);

    let reply = desk.request_pull().await;

    assert_eq!(reply["session"], "hub");
    assert_eq!(reply["hubListening"], true);
    assert_eq!(reply["item"]["pending"], true);
    let typed = hub.until_typed_count(1).await;
    desk.prompt(&hub, &[mark_of(&typed[0])]).await;
    desk.hub_does(&hub, "state", &json!({"state": "deploying"}))
        .await;

    let again = desk.request_pull().await;
    assert_eq!(again["item"]["deployState"], "deploying");
    done(&desk.request(&json!({"url": OTHER_PULL})).await);

    let typed = hub.until_typed_count(2).await;
    assert_eq!(without_marks(&typed), [REQUESTED, OTHER_REQUESTED]);
}

#[tokio::test]
async fn of_two_hubs_the_accepted_one_is_given_the_request() {
    let desk = HubDesk::new();
    let accepted = desk.accepted("hub").await;
    let declared = desk.session("other");
    desk.declare(&declared, true).await;

    let reply = desk.request_pull().await;

    assert_eq!(reply["session"], "hub");
    accepted.until_typed_count(1).await;
    assert_eq!(declared.typed(), [""; 0]);
}

#[tokio::test]
async fn an_unconfirmed_request_is_typed_again_when_the_owner_asks() {
    for typed in ["failed", "sent"] {
        let delivery = json!({"ref": 4, "typed": typed, "typedAt": 1.0, "confirmed": false});
        let deliveries = json!({"deploy-shop-42#request": delivery});
        let (desk, hub) = updated_under_a_hub(&deliveries, Keys::Answers);

        desk.request_pull().await;
        let entry = desk.entry(CARRIED).await;
        assert_eq!(entry["lines"][0]["state"], "unconfirmed", "{typed}");
        assert_eq!(entry["can"], json!(["note", "call_off", "resend"]));
        let resent = desk.owner(&format!("/{CARRIED}/resend"), &json!({})).await;

        assert_eq!(done(&resent)["entry"]["lines"][0]["state"], "due");
        let line = format!("Board: deploy requested: {PULL} (deployment {CARRIED})");
        hub.until_typed(&[&format!("{line} [[board:hub-4]]")]).await;
        assert_eq!(desk.told(&["sent_again"]), ["sent_again"]);
    }
}

#[tokio::test]
async fn a_request_the_hub_ended_before_taking_goes_to_the_next_hub() {
    let desk = HubDesk::new();
    let ended = desk.accepted("hub").await;
    desk.request_pull().await;
    ended.until_typed_count(1).await;
    desk.end(ended).await;

    let status = done(&desk.board.get(STATUS).await);
    assert_eq!(status["hubListening"], false);
    assert_eq!(desk.entry(ENTRY).await["waits"], "needs_hub");
    let next = desk.accepted("next").await;

    let typed = next.until_typed_count(1).await;
    assert_eq!(without_marks(&typed), [REQUESTED]);
    assert!(mark_of(&typed[0]).starts_with("[[board:next-"));
}

#[tokio::test]
async fn a_restart_before_the_confirmation_types_nothing_twice() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    let first = hub.until_typed_count(1).await;

    let desk = desk.restarted();
    drop(desk.board.app.spawn_background());
    done(&desk.request(&json!({"url": OTHER_PULL})).await);

    let typed = hub.until_typed_count(2).await;
    assert_eq!(without_marks(&typed), [REQUESTED, OTHER_REQUESTED]);
    assert_eq!(desk.entry(ENTRY).await["lines"][0]["state"], "sent");
    desk.prompt(&hub, &[mark_of(&first[0])]).await;
    assert_eq!(desk.entry(ENTRY).await["lines"][0]["state"], "confirmed");
}

#[tokio::test]
async fn a_paused_hub_is_given_its_lines_once_it_is_resumed() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    let paused = json!({"force": false});
    done(&desk.board.post("/api/sessions/hub/pause", &paused).await);
    hub.until_typed_count(1).await;

    let reply = desk.request_pull().await;

    assert_eq!(reply["hubListening"], true);
    assert_eq!(desk.deploys().await["hub"]["state"], "paused");
    assert_eq!(desk.entry(ENTRY).await["lines"][0]["state"], "due");

    let resumed = desk
        .board
        .post("/api/sessions/hub/resume", &json!({}))
        .await;
    done(&resumed);

    let typed = hub.until_typed_count(3).await;
    assert!(typed[0].starts_with("Board: pause."), "{typed:?}");
    assert!(typed[1].starts_with("Board: resume."), "{typed:?}");
    assert_eq!(without_marks(&typed[2..]), [REQUESTED]);
}

#[tokio::test]
async fn a_hub_goes_on_under_its_new_id() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    hub.until_typed_count(1).await;

    let hub = desk.clear(hub, "moved").await;

    let shown = desk.deploys().await["hub"].clone();
    assert_eq!(
        (&shown["state"], &shown["sid"]),
        (&json!("running"), &json!("moved"))
    );
    done(&desk.request(&json!({"url": OTHER_PULL})).await);
    let typed = hub.until_typed_count(2).await;
    assert_eq!(without_marks(&typed)[1], OTHER_REQUESTED);
    assert!(mark_of(&typed[1]).starts_with("[[board:moved-"));
    let merging = desk
        .hub_does(&hub, "state", &json!({"state": "merging"}))
        .await;
    assert_eq!(merging["deployState"], "merging");
}

#[tokio::test]
async fn a_line_of_a_replaced_hub_is_confirmed_by_the_new_one_alone() {
    let desk = HubDesk::new();
    let replaced = desk.accepted("hub").await;
    desk.request_pull().await;
    let old = replaced.until_typed_count(1).await;

    let hub = desk.accepted("next").await;

    let new = hub.until_typed_count(1).await;
    assert_eq!(without_marks(&new), [REQUESTED]);
    desk.prompt(&replaced, &[mark_of(&old[0])]).await;
    desk.prompt(&hub, &[mark_of(&old[0])]).await;
    assert_eq!(desk.entry(ENTRY).await["lines"][0]["state"], "sent");
    desk.prompt(&hub, &[mark_of(&new[0])]).await;
    assert_eq!(desk.entry(ENTRY).await["lines"][0]["state"], "confirmed");

    let before = desk.stored_queue();
    let late = desk
        .hub_post(
            &replaced,
            &format!("/{ENTRY}/state"),
            &json!({"state": "merging"}),
        )
        .await;
    assert_refused(&late, StatusCode::FORBIDDEN, NOT_ACCEPTED);
    assert_eq!(desk.stored_queue(), before);
}

#[tokio::test]
async fn the_look_through_the_boards_lets_go_of_a_hub_that_ended() {
    let desk = HubDesk::new().sweeping_every(Duration::from_millis(20));
    drop(desk.board.app.spawn_background());
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    let typed = hub.until_typed_count(1).await;
    desk.prompt(&hub, &[mark_of(&typed[0])]).await;
    let before = desk.stored_queue();

    desk.end(hub).await;

    until("let go of the hub", || desk.stored_queue() != before).await;
    let entry = desk.entry(ENTRY).await;
    assert_eq!(entry["state"], "requested");
    assert_eq!(desk.deploys().await["hub"]["state"], "none");
}

#[tokio::test]
async fn a_held_deployment_goes_on_when_the_owner_says_so() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    hub.until_typed_count(1).await;

    desk.hub_does(&hub, "hold", &json!({"before": "production"}))
        .await;

    let held = desk.entry(ENTRY).await;
    assert_eq!(held["state"], "needs_you");
    assert_eq!(held["hold"]["before"], "production");
    assert_eq!(held["waits"], "held");
    assert_eq!(held["can"], json!(["note", "go_on", "call_off"]));

    let lifted = desk.press("go-on", &json!({})).await;

    assert_eq!(lifted.get("hold"), None);
    assert_eq!(lifted["state"], "queued");
    assert_eq!(lifted["signals"][0]["before"], "production");
    let typed = hub.until_typed_count(2).await;
    assert_eq!(
        without_marks(&typed)[1],
        format!("Board: go on: {PULL} (deployment {ENTRY})")
    );
    let text = done(&desk.hub_get(&hub, &format!("/{ENTRY}")).await)["text"].clone();
    let text = text.as_str().expect("a text");
    assert!(text.contains("go on, held before production"), "{text}");
    assert_eq!(
        desk.told(&["deploy"]),
        [
            "deploy_hub_accepted",
            "deploy_queued",
            "deploy_held",
            "deploy_signal"
        ]
    );
}

#[tokio::test]
async fn a_deploy_note_is_read_by_the_hub_and_typed_or_logged_nowhere() {
    const NOTE: &str = "Wait for the quince migration";
    const CHANGED: &str = "The quince migration is done";
    capture_logs();
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;

    done(&desk.request(&json!({"url": PULL, "note": NOTE})).await);

    let typed = hub.until_typed_count(1).await;
    assert_eq!(
        without_marks(&typed),
        [format!(
            "Board: deploy requested, with a note: {PULL} (deployment {ENTRY})"
        )]
    );
    let text = done(&desk.hub_get(&hub, &format!("/{ENTRY}")).await)["text"].clone();
    let text = text.as_str().expect("a text");
    assert!(text.contains(&format!("> {NOTE}")), "{text}");
    assert!(text.contains("the owner's words"), "{text}");

    desk.hub_does(&hub, "state", &json!({"state": "merging"}))
        .await;
    let changed = desk.press("note", &json!({"note": CHANGED})).await;
    assert_eq!(changed["note"]["text"], CHANGED);
    let typed = hub.until_typed_count(2).await;
    assert_eq!(
        without_marks(&typed)[1],
        format!("Board: note changed: {PULL} (deployment {ENTRY})")
    );
    let removed = desk.press("note", &json!({"note": null})).await;
    assert_eq!(removed.get("note"), None);

    assert_eq!(
        desk.told(&["deploy_note"]),
        ["deploy_note_changed", "deploy_note_changed"]
    );
    for told in [json!(desk.board.events()).to_string(), logged()] {
        assert!(!told.contains("quince"), "a note was logged");
    }
}

#[tokio::test]
async fn a_deployment_is_called_off_with_and_without_a_hub_that_has_it() {
    let desk = HubDesk::new();
    let hub = desk.session("hub");
    desk.declare(&hub, true).await;
    desk.request_pull().await;
    assert_eq!(desk.press("call-off", &json!({})).await, Value::Null);
    assert_eq!(desk.entry(ENTRY).await, Value::Null);

    desk.accept(&hub).await;
    done(&desk.hub_post(&hub, "", &json!({"url": PULL})).await);
    desk.hub_does(&hub, "hold", &json!({"before": "production"}))
        .await;
    let told = desk.press("call-off", &json!({})).await;

    assert_eq!(told["can"], json!([]));
    let typed = hub.until_typed_count(1).await;
    assert_eq!(
        without_marks(&typed),
        [format!("Board: called off: {PULL} (deployment {ENTRY})")]
    );
    let held_again = desk
        .hub_post(
            &hub,
            &format!("/{ENTRY}/hold"),
            &json!({"before": "production"}),
        )
        .await;
    let sentence = format!("deployment {ENTRY} was called off; end it as cancelled");
    assert_refused(&held_again, StatusCode::CONFLICT, &sentence);
    desk.hub_does(&hub, "state", &json!({"state": "cancelled"}))
        .await;
    let ended = desk.entry(ENTRY).await;
    assert_eq!(ended["state"], "cancelled");
    assert_eq!(ended["can"], json!(["deploy_again"]));
}

#[tokio::test]
async fn what_the_owner_cannot_do_is_refused_and_changes_nothing() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    done(&desk.hub_post(&hub, "", &json!({"url": PULL})).await);
    desk.hub_does(&hub, "state", &json!({"state": "merging"}))
        .await;
    let before = (desk.stored_queue(), desk.told(&["deploy"]));
    let on_entry = |action: &str| format!("/{ENTRY}/{action}");
    let nothing = || json!({});

    for (path, body, status, sentence) in [
        (
            on_entry("note"),
            nothing(),
            400,
            "note must be a text or null".to_owned(),
        ),
        (
            on_entry("note"),
            json!({"note": "x".repeat(501)}),
            400,
            "a deploy note has at most 500 characters".to_owned(),
        ),
        (
            on_entry("go-on"),
            nothing(),
            409,
            format!("deployment {ENTRY} is not held"),
        ),
        (
            on_entry("call-off"),
            nothing(),
            409,
            format!(
                "the deploy hub is working on deployment {ENTRY}, so it cannot be called off now"
            ),
        ),
        (
            on_entry("resend"),
            nothing(),
            409,
            format!("deployment {ENTRY} has no unconfirmed message to send again"),
        ),
        (
            "/deploy-unknown/go-on".to_owned(),
            nothing(),
            404,
            "no deployment deploy-unknown on this board".to_owned(),
        ),
        (
            "/hub/accept".to_owned(),
            nothing(),
            400,
            "sid must be a text".to_owned(),
        ),
        (
            "/hub/accept".to_owned(),
            json!({"sid": "unknown"}),
            409,
            "session unknown does not say that it is a deploy hub".to_owned(),
        ),
    ] {
        let reply = desk.owner(&path, &body).await;
        let status = StatusCode::from_u16(status).expect("a status");
        assert_refused(&reply, status, &sentence);
        assert_eq!((desk.stored_queue(), desk.told(&["deploy"])), before);
    }
}

#[tokio::test]
async fn a_session_with_its_key_is_refused_what_is_the_owners() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    hub.until_typed_count(1).await;
    let before = desk.stored_queue();
    let sentence = "this is not for a session";

    let list = desk.as_hub(&hub, Method::GET, "/api/deploys", None).await;
    assert_refused(&list, StatusCode::FORBIDDEN, sentence);
    for (path, body) in [
        (
            "/api/deploy-requests".to_owned(),
            json!({"url": OTHER_PULL}),
        ),
        (
            format!("/api/deploys/{ENTRY}/note"),
            json!({"note": "Mine"}),
        ),
        (format!("/api/deploys/{ENTRY}/go-on"), json!({})),
        (format!("/api/deploys/{ENTRY}/call-off"), json!({})),
        (format!("/api/deploys/{ENTRY}/resend"), json!({})),
        ("/api/deploys/hub/accept".to_owned(), json!({"sid": "hub"})),
        ("/api/deploys/hub/start".to_owned(), json!({})),
    ] {
        let reply = desk.as_hub(&hub, Method::POST, &path, Some(&body)).await;
        assert_refused(&reply, StatusCode::FORBIDDEN, sentence);
    }
    assert_eq!(desk.stored_queue(), before);
}

#[tokio::test]
async fn a_session_that_is_not_accepted_can_only_declare_itself_and_ask() {
    let desk = HubDesk::new();
    let hub = desk.accepted("hub").await;
    done(&desk.hub_post(&hub, "", &json!({"url": PULL})).await);
    let other = desk.session("other");

    for is_declared in [false, true] {
        if is_declared {
            desk.declare(&other, true).await;
        }
        let before = desk.stored_queue();
        for operation in [String::new(), format!("/{ENTRY}")] {
            let reply = desk.hub_get(&other, &operation).await;
            assert_refused(&reply, StatusCode::FORBIDDEN, NOT_ACCEPTED);
        }
        for (operation, body) in [
            (String::new(), json!({"url": OTHER_PULL})),
            (format!("/{ENTRY}/state"), json!({"state": "merging"})),
            (format!("/{ENTRY}/note"), json!({"note": "Mine"})),
            (format!("/{ENTRY}/hold"), json!({"before": "production"})),
        ] {
            let reply = desk.hub_post(&other, &operation, &body).await;
            assert_refused(&reply, StatusCode::FORBIDDEN, NOT_ACCEPTED);
        }
        assert_eq!(desk.stored_queue(), before);

        let waited = format!("/api/sessions/other/pull-deployments?pulls={PULL}");
        let found = desk.as_hub(&other, Method::GET, &waited, None).await;
        let row = done(&found)["pulls"][0]["row"].clone();
        assert_eq!(
            (&row["deployState"], &row["hubLive"]),
            (&json!("queued"), &json!(true))
        );
    }
}

#[tokio::test]
async fn a_hub_without_a_key_is_refused_and_shown_as_such() {
    let (desk, _hub) = updated_under_a_hub(&json!({}), Keys::KnowsNone);
    drop(desk.board.app.spawn_background());

    let hub = desk.until_hub_is("keyless").await;

    assert_eq!(hub["sid"], "hub");
    assert_eq!(hub["problem"], KEYLESS);
    let before = desk.stored_queue();
    let state = json!({"state": "merging"});
    let path = format!("/api/sessions/hub/deployments/{CARRIED}/state");
    let reply = desk.board.post(&path, &state).await;
    assert_refused(&reply, StatusCode::FORBIDDEN, KEYLESS);
    let list = desk.board.get("/api/sessions/hub/deployments").await;
    assert_refused(&list, StatusCode::FORBIDDEN, KEYLESS);
    assert_eq!(desk.stored_queue(), before);
}

#[tokio::test]
async fn a_hub_that_ran_through_the_update_goes_on_without_notes() {
    let (desk, hub) = updated_under_a_hub(&json!({}), Keys::Answers);
    drop(desk.board.app.spawn_background());

    let line = format!("Board: deploy requested: {PULL} (deployment {CARRIED})");
    assert_eq!(without_marks(&hub.until_typed_count(1).await), [line]);
    assert_eq!(desk.deploys().await["hub"]["state"], "running");
    let with_note = json!({"url": OTHER_PULL, "note": "Slowly"});
    done(&desk.request(&with_note).await);
    let waiting = desk.entry("deploy-example-org-depot-7").await;
    assert_eq!(
        (&waiting["state"], &waiting["waits"]),
        (&json!("requested"), &json!("note_unread"))
    );
    let before = desk.stored_queue();
    let noted = desk
        .owner(&format!("/{CARRIED}/note"), &json!({"note": "Slowly"}))
        .await;
    assert_refused(&noted, StatusCode::CONFLICT, READS_NO_NOTES);
    assert_eq!(desk.stored_queue(), before);
    assert_eq!(hub.typed().len(), 1);

    let state = json!({"state": "succeeded"});
    done(
        &desk
            .hub_post(&hub, &format!("/{CARRIED}/state"), &state)
            .await,
    );
    assert_eq!(desk.entry(CARRIED).await["section"], "deployed");
}

#[tokio::test]
async fn the_boards_are_carried_over_at_the_first_start_alone() {
    let desk = HubDesk::over(|state| {
        let board = running_board("hub", &json!({CARRIED: requested_row()}));
        write_board_into(state, "hub", &board);
    });
    assert_eq!(desk.entry(CARRIED).await["requestedBy"], "hub");
    let called_off = desk
        .owner(&format!("/{CARRIED}/call-off"), &json!({}))
        .await;
    assert_eq!(done(&called_off), json!({"entry": null}));

    let desk = desk.restarted();

    assert_eq!(desk.deploys().await["entries"], json!([]));
    assert_eq!(shown(&desk, "hub").await["items"], json!([]));
}

#[tokio::test]
async fn a_queue_of_another_version_is_left_alone_and_named() {
    const NEWER: &str = r#"{"version": 2}"#;
    let desk = HubDesk::over(|state| {
        PrivateDirectory::new(state.join("private"))
            .write("deploy-queue.json", NEWER.as_bytes())
            .expect("the queue file");
        let board = running_board("hub", &json!({CARRIED: requested_row()}));
        write_board_into(state, "hub", &board);
    });

    let reply = desk.request(&json!({"url": PULL})).await;

    assert_eq!(reply.status, StatusCode::CONFLICT);
    let error = reply.error();
    assert!(error.contains("deploy-queue.json"), "{error}");
    assert_eq!(desk.stored_queue().as_deref(), Some(NEWER));
    done(&desk.board.get("/api/board").await);
}

#[tokio::test]
async fn an_offer_is_shown_until_the_pull_request_is_requested() {
    let desk = HubDesk::new();
    let items = json!({
        "cart": {"kind": "pr", "status": "open", "title": "Add a cart", "url": PULL},
        "n": {"kind": "note", "status": "open", "title": "Read me"},
    });
    let _shop = desk.session_with("shop", &items);
    assert_eq!(summary(&desk).await, Value::Null);
    let cart = |session: Value| {
        let items = session["items"].as_array().expect("items").clone();
        items
            .into_iter()
            .find(|item| item["id"] == "cart")
            .expect("the item")
    };
    assert_eq!(
        cart(shown(&desk, "shop").await)["deploy"],
        json!({"can": true})
    );

    let offer = json!({"deployReady": true});
    done(
        &desk
            .board
            .patch("/api/sessions/shop/items/cart", &offer)
            .await,
    );

    let offers = desk.deploys().await["offers"].clone();
    assert_eq!(
        offers,
        json!([{
            "sid": "shop", "item": "cart", "url": PULL, "owner": "example-org", "repo": "shop",
            "number": 42, "title": "Add a cart",
        }])
    );
    assert_eq!(
        summary(&desk).await,
        json!({"waiting": 0, "underWay": 0, "offered": 1, "calls": []})
    );

    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    hub.until_typed_count(1).await;

    let entry = desk.entry(ENTRY).await;
    assert_eq!(
        (&entry["title"], &entry["offeredBy"]),
        (&json!("Add a cart"), &json!("shop"))
    );
    assert_eq!(
        cart(shown(&desk, "shop").await)["deploy"],
        json!({"id": ENTRY, "state": "requested"})
    );
    assert_eq!(
        summary(&desk).await,
        json!({"waiting": 0, "underWay": 1, "offered": 0, "calls": []})
    );
    let on_hub = shown(&desk, "hub").await["items"][0].clone();
    assert_eq!(
        (&on_hub["id"], &on_hub["kind"]),
        (&json!(ENTRY), &json!("deploy"))
    );
}

#[tokio::test]
async fn only_an_open_pull_request_is_offered() {
    let desk = HubDesk::new();
    let items = json!({
        "cart": {"kind": "pr", "status": "done", "title": "Add a cart", "url": PULL},
        "n": {"kind": "note", "status": "open", "title": "Read me"},
        "open": {"kind": "pr", "status": "open", "title": "Add a depot", "url": OTHER_PULL},
    });
    let _shop = desk.session_with("shop", &items);
    let before = desk.board.read_board("shop");
    let none = |item| {
        format!(
            "item {item} is no open pull request of this session, so it cannot be offered for deploy"
        )
    };

    for (item, ready, status, sentence) in [
        ("cart", json!(true), StatusCode::CONFLICT, none("cart")),
        ("n", json!(true), StatusCode::CONFLICT, none("n")),
        (
            "open",
            json!("yes"),
            StatusCode::BAD_REQUEST,
            "deployReady must be true or false".to_owned(),
        ),
    ] {
        let path = format!("/api/sessions/shop/items/{item}");
        let reply = desk
            .board
            .patch(&path, &json!({"deployReady": ready}))
            .await;
        assert_refused(&reply, status, &sentence);
    }
    assert_eq!(desk.board.read_board("shop"), before);
}

#[tokio::test]
async fn a_session_that_waits_to_be_accepted_calls_the_owner() {
    let desk = HubDesk::new();
    let hub = desk.session("hub");
    desk.declare(&hub, true).await;

    let reply = desk.request_pull().await;

    assert_eq!(reply["hubListening"], false);
    let expected = json!({
        "waiting": 1, "underWay": 1, "offered": 0,
        "calls": [{"key": "accept:hub", "kind": "accept"}],
    });
    assert_eq!(summary(&desk).await, expected);
    assert_eq!(hub.typed(), [""; 0]);

    let accepted = desk.accept(&hub).await;

    assert_eq!(
        (&accepted["state"], &accepted["sid"]),
        (&json!("running"), &json!("hub"))
    );
    assert_eq!(without_marks(&hub.until_typed_count(1).await), [REQUESTED]);
}
