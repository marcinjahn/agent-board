mod common;

use axum::http::StatusCode;
use common::Harness;
use serde_json::{Value, json};

fn board_with(items: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 10,
        "session": {"title": "S", "updatedAt": "2026-12-15T10:00:00Z"},
        "items": items,
        "deliveries": {},
    })
}

fn harness_with(items: &Value) -> Harness {
    let board = Harness::new();
    board.write_board("s", &board_with(items));
    board
}

#[tokio::test]
async fn patching_an_item_creates_it_open_and_ignores_what_the_server_derives() {
    let board = harness_with(&json!({}));
    let reply = board
        .patch(
            "/api/sessions/s/items/i",
            &json!({
                "kind": "note",
                "title": "Hello",
                "id": "other",
                "user": {"done": true},
                "updatedAt": "then",
                "seq": 99,
                "requestSeq": 98,
                "pending": true,
                "deliveries": 5,
                "woken": true,
                "unconfirmed": true,
                "automatic": true,
                "prStateRead": true,
            }),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let item = reply.json();
    assert_eq!(item["id"], "i");
    assert_eq!(item["status"], "open");
    assert_eq!(item["title"], "Hello");
    assert_eq!(item["seq"], 11);
    assert!(item.get("pending").is_none());
    assert!(item.get("user").is_none());

    let stored = board.read_board("s");
    assert_eq!(stored["seq"], 11);
    assert_eq!(stored["items"]["i"]["seq"], 11);
    assert_eq!(
        stored["items"]["i"]["updatedAt"],
        stored["session"]["updatedAt"]
    );
    assert_ne!(stored["session"]["updatedAt"], "2026-12-15T10:00:00Z");
    let keys: Vec<_> = stored["items"]["i"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["status", "kind", "title", "updatedAt", "seq"]);
}

#[tokio::test]
async fn closing_an_item_stamps_it_and_reopening_clears_the_stamp() {
    let board = harness_with(&json!({"i": {"kind": "note", "status": "open"}}));
    let closed = board
        .patch("/api/sessions/s/items/i", &json!({"status": "done"}))
        .await;
    let resolved = closed.json()["resolvedAt"].as_str().unwrap().to_owned();
    assert!(resolved.ends_with('Z'));

    let again = board
        .patch("/api/sessions/s/items/i", &json!({"title": "x"}))
        .await;
    assert_eq!(
        again.json()["resolvedAt"],
        resolved,
        "a closed item stays as resolved as it was"
    );

    let reopened = board
        .patch("/api/sessions/s/items/i", &json!({"status": "open"}))
        .await;
    assert!(reopened.json().get("resolvedAt").is_none());
}

#[tokio::test]
async fn only_an_item_opened_again_loses_what_the_user_handed_back() {
    let tick = json!({"done": true, "seq": 4});
    for (status, change, kept) in [
        ("done", json!({"status": "open", "note": "not yet"}), false),
        ("dropped", json!({"status": "open"}), false),
        ("open", json!({"status": "open", "note": "not yet"}), true),
        ("open", json!({"note": "not yet"}), true),
        ("done", json!({"note": "all good"}), true),
        ("open", json!({"status": "done"}), true),
    ] {
        let board = harness_with(&json!({
            "i": {"kind": "action", "status": status, "title": "Log in", "user": tick},
        }));
        let reply = board.patch("/api/sessions/s/items/i", &change).await;
        assert_eq!(reply.status, StatusCode::OK);
        let expected = kept.then_some(&tick);
        assert_eq!(reply.json().get("user"), expected, "{status} {change}");
        let stored = board.read_board("s");
        assert_eq!(stored["items"]["i"].get("user"), expected);
    }
}

#[tokio::test]
async fn an_item_on_a_session_without_a_board_is_a_404() {
    let board = Harness::new();
    let reply = board.patch("/api/sessions/none/items/i", &json!({})).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(
        reply.error(),
        "session none has no board yet; create it with `session-board session`"
    );
}

#[tokio::test]
async fn options_that_the_page_cannot_draw_are_refused() {
    let board = harness_with(&json!({}));
    let message = r#"options must be a list of {"label": "...", "detail": "..."} objects, each with a label; detail is optional"#;
    for options in [
        json!("yes"),
        json!({"label": "A"}),
        json!(["A"]),
        json!([{"detail": "no label"}]),
        json!([{"label": ""}]),
        json!([{"label": "   "}]),
        json!([{"label": 1}]),
        json!([{"label": "A", "detail": null}]),
        json!([{"label": "A", "detail": 2}]),
        json!([{"label": "A"}, 7]),
    ] {
        let reply = board
            .patch(
                "/api/sessions/s/items/i",
                &json!({"kind": "decision", "options": options}),
            )
            .await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{options}");
        assert_eq!(reply.error(), message);
    }
    assert!(
        board.read_board("s")["items"]
            .as_object()
            .unwrap()
            .is_empty()
    );

    for options in [
        json!([]),
        json!(null),
        json!([{"label": "A"}, {"label": "B", "detail": ""}, {"label": "C", "detail": "why", "other": 1}]),
    ] {
        let reply = board
            .patch(
                "/api/sessions/s/items/i",
                &json!({"kind": "decision", "options": options}),
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{options}");
    }
}

#[tokio::test]
async fn command_blocks_are_stored_and_returned_character_for_character() {
    let board = harness_with(&json!({}));
    let commands = json!([
        {"label": "On the host, in fish", "text": "cd ~/code\n\tjj git fetch\n"},
        {"text": "  echo 'zażółć 🦀'  ", "other": [1]},
    ]);

    let written = board
        .patch(
            "/api/sessions/s/items/i",
            &json!({"kind": "action", "commands": commands}),
        )
        .await;

    assert_eq!(written.status, StatusCode::OK);
    assert_eq!(written.json()["commands"], commands);
    let shown = board.get("/api/board").await.json();
    assert_eq!(shown["sessions"][0]["items"][0]["commands"], commands);
    assert_eq!(board.read_board("s")["items"]["i"]["commands"], commands);
}

#[tokio::test]
async fn command_blocks_that_break_the_rule_are_refused_and_nothing_is_written() {
    let board = harness_with(&json!({
        "i": {"kind": "action", "title": "Before", "commands": [{"text": "ls"}]},
    }));
    let before = board.read_board("s");
    for (commands, broken) in [
        (json!("ls"), "the value is a list or null"),
        (
            json!(vec![json!({"text": "ls"}); 9]),
            "there are at most 8 blocks",
        ),
        (json!(["ls"]), "every block is an object"),
        (json!([{}]), "every block has a text, which is a string"),
        (json!([{"text": " "}]), "a text is not only white space"),
        (
            json!([{"text": "a".repeat(2001)}]),
            "a text is at most 2000 characters",
        ),
        (
            json!([{"text": "a\r\n"}]),
            "a text cannot contain the character U+000D",
        ),
        (
            json!([{"text": "ls", "label": null}]),
            "a label, when given, is a string",
        ),
        (
            json!([{"text": "ls", "label": ""}]),
            "a label is not only white space",
        ),
        (
            json!([{"text": "ls", "label": "a".repeat(121)}]),
            "a label is at most 120 characters",
        ),
        (
            json!([{"text": "ls", "label": "a\nb"}]),
            "a label is one line",
        ),
        (
            json!([{"text": "ls", "label": "a\u{202e}"}]),
            "a label cannot contain the character U+202E",
        ),
    ] {
        let message = format!(
            r#"commands must be a list of {{"text": "...", "label": "..."}} objects, label optional: {broken}"#
        );
        for item in ["i", "new"] {
            let reply = board
                .patch(
                    &format!("/api/sessions/s/items/{item}"),
                    &json!({"title": "After", "status": "done", "commands": commands}),
                )
                .await;
            assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{commands}");
            assert_eq!(reply.error(), message);
        }
        assert_eq!(board.read_board("s"), before, "{commands}");
    }
}

#[tokio::test]
async fn an_item_without_command_blocks_can_say_so_with_null_or_an_empty_list() {
    let board = harness_with(&json!({"i": {"kind": "note", "commands": [{"text": "ls"}]}}));
    for commands in [json!(null), json!([])] {
        let reply = board
            .patch("/api/sessions/s/items/i", &json!({"commands": commands}))
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{commands}");
        assert_eq!(
            board.read_board("s")["items"]["i"].get("commands"),
            Some(&commands)
        );
    }
}

#[tokio::test]
async fn a_stored_board_with_malformed_command_blocks_is_shown_and_can_be_written() {
    let board = harness_with(&json!({
        "i": {"kind": "action", "status": "open", "commands": "rm\r"},
    }));
    let shown = board.get("/api/board").await.json();
    assert_eq!(shown["sessions"][0]["items"][0]["commands"], "rm\r");

    let reply = board
        .patch("/api/sessions/s/items/i", &json!({"title": "x"}))
        .await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["commands"], "rm\r");
    assert_eq!(board.read_board("s")["items"]["i"]["commands"], "rm\r");
}

#[tokio::test]
async fn a_link_must_say_what_it_leads_to_except_on_pull_requests_and_deployments() {
    let board = harness_with(&json!({"named": {"kind": "note", "linkLabel": "The docs"}}));
    let message = "say in linkLabel what the url leads to, so the page can name its link";

    let unnamed = board
        .patch(
            "/api/sessions/s/items/a",
            &json!({"kind": "note", "url": "https://example.com"}),
        )
        .await;
    assert_eq!(unnamed.status, StatusCode::BAD_REQUEST);
    assert_eq!(unnamed.error(), message);
    assert!(board.read_board("s")["items"].get("a").is_none());

    let blank = board
        .patch(
            "/api/sessions/s/items/a",
            &json!({"kind": "note", "url": "https://example.com", "linkLabel": ""}),
        )
        .await;
    assert_eq!(blank.error(), message);

    for allowed in [
        json!({"kind": "note", "url": "https://example.com", "linkLabel": "Docs"}),
        json!({"kind": "pr", "url": "https://example.com"}),
        json!({"kind": "deploy", "url": "https://example.com"}),
        json!({"kind": "note", "url": ""}),
        json!({"kind": "note", "title": "no link"}),
    ] {
        let reply = board.patch("/api/sessions/s/items/b", &allowed).await;
        assert_eq!(reply.status, StatusCode::OK, "{allowed}");
    }

    let named = board
        .patch(
            "/api/sessions/s/items/named",
            &json!({"url": "https://example.com"}),
        )
        .await;
    assert_eq!(
        named.status,
        StatusCode::OK,
        "the label the item has already names the link"
    );
}

#[tokio::test]
async fn a_write_that_ends_an_input_confirms_it_and_records_the_confirmation() {
    let board = harness_with(&json!({
        "pick": {
            "kind": "decision", "status": "open",
            "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 8},
        },
    }));
    let shown = board.post("/api/sessions/s/shown", &json!({})).await;
    assert_eq!(shown.json()["items"][0]["pending"], true);

    let reply = board
        .patch("/api/sessions/s/items/pick", &json!({"status": "done"}))
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.json().get("pending").is_none());

    let stored = board.read_board("s");
    assert_eq!(stored["deliveries"]["pick"]["confirmed"], true);
    let events = board.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["event"], "confirmed");
    assert_eq!(events[0]["session"], "s");
    assert_eq!(events[0]["item"], "pick");
    assert_eq!(events[0]["ref"], 8);
    assert_eq!(events[0]["input"], "hand_back");
    assert_eq!(events[0]["deliveries"], 0);
    assert_eq!(events[0]["seen"], "show");
}

#[tokio::test]
async fn a_write_beside_an_input_that_the_session_cannot_have_seen_confirms_nothing() {
    let board = harness_with(&json!({
        "pick": {
            "kind": "decision", "status": "open",
            "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 8},
        },
    }));
    let reply = board
        .patch("/api/sessions/s/items/pick", &json!({"note": "thinking"}))
        .await;
    assert_eq!(reply.json()["pending"], true);
    assert_eq!(board.events().len(), 0);
}

#[tokio::test]
async fn the_user_hands_an_answer_back_on_a_decision() {
    let board = harness_with(&json!({"pick": {"kind": "decision", "status": "open"}}));
    let reply = board
        .post(
            "/api/sessions/s/items/pick/user",
            &json!({"answer": "B", "done": false, "extra": 1}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let item = reply.json();
    assert_eq!(item["id"], "pick");
    assert_eq!(item["user"]["answer"], "B");
    assert_eq!(item["user"]["done"], false);
    assert!(item["user"].get("extra").is_none());
    assert_eq!(item["user"]["seq"], 11);
    assert!(item["user"]["at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(item["pending"], true);

    assert_eq!(board.read_board("s")["seq"], 11);
    let events = board.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["event"], "handed_back");
    assert_eq!(events[0]["ref"], 11);
    assert_eq!(events[0]["kind"], "decision");
    assert!(events[0].get("by").is_none());
}

#[tokio::test]
async fn handing_back_on_an_item_the_board_does_not_have_is_a_404() {
    let board = harness_with(&json!({}));
    let reply = board
        .post("/api/sessions/s/items/ghost/user", &json!({"done": true}))
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.error(), "no item ghost on this board");
    assert_eq!(board.read_board("s")["seq"], 10);
}

#[tokio::test]
async fn an_agent_marks_an_open_action_done_and_the_session_is_woken_as_by_a_tick() {
    let board = harness_with(&json!({"todo": {"kind": "action", "status": "open"}}));
    let reply = board
        .post(
            "/api/sessions/s/items/todo/done",
            &json!({"note": "  all done  "}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let item = reply.json();
    let user = item["user"].as_object().unwrap();
    let keys: Vec<_> = user.keys().collect();
    assert_eq!(keys, ["done", "by", "note", "at", "seq"]);
    assert_eq!(user["done"], true);
    assert_eq!(user["by"], "agent");
    assert_eq!(user["note"], "all done");

    let events = board.events();
    assert_eq!(events[0]["event"], "handed_back");
    assert_eq!(events[0]["by"], "agent");
    assert_eq!(events[0]["kind"], "action");
}

#[tokio::test]
async fn an_agents_note_is_kept_as_text_and_cut_to_500_characters() {
    let board = harness_with(
        &json!({"a": {"kind": "action"}, "b": {"kind": "action"}, "c": {"kind": "action"}}),
    );
    let long = board
        .post(
            "/api/sessions/s/items/a/done",
            &json!({"note": "\u{142}".repeat(600)}),
        )
        .await;
    assert_eq!(
        long.json()["user"]["note"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        500
    );

    let number = board
        .post("/api/sessions/s/items/b/done", &json!({"note": 12}))
        .await;
    assert_eq!(number.json()["user"]["note"], "12");

    let blank = board
        .post("/api/sessions/s/items/c/done", &json!({"note": "   "}))
        .await;
    assert!(blank.json()["user"].get("note").is_none());
}

#[tokio::test]
async fn an_agent_cannot_mark_what_is_no_open_action_done() {
    let board = harness_with(&json!({
        "idea": {"kind": "note", "status": "open"},
        "old": {"kind": "action", "status": "done"},
        "gone": {"kind": "action", "status": "dropped"},
    }));
    let note = board
        .post("/api/sessions/s/items/idea/done", &json!({}))
        .await;
    assert_eq!(note.status, StatusCode::CONFLICT);
    assert_eq!(
        note.error(),
        "item idea is no action, so it cannot be marked done"
    );

    let done = board
        .post("/api/sessions/s/items/old/done", &json!({}))
        .await;
    assert_eq!(done.status, StatusCode::CONFLICT);
    assert_eq!(done.error(), "item old is already done");

    let dropped = board
        .post("/api/sessions/s/items/gone/done", &json!({}))
        .await;
    assert_eq!(dropped.error(), "item gone is already dropped");

    let missing = board
        .post("/api/sessions/s/items/ghost/done", &json!({}))
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.error(), "no item ghost on this board");
    assert_eq!(board.events().len(), 0);
}
