use crate::common::Harness;
use axum::http::StatusCode;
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
                "createdAt": "then",
                "updatedAt": "then",
                "seq": 99,
                "requestSeq": 98,
                "pending": true,
                "automatic": true,
                "prStateRead": true,
                "prState": "open",
                "checks": "passing",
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
    assert_eq!(
        stored["items"]["i"]["createdAt"],
        stored["items"]["i"]["updatedAt"]
    );
    assert_ne!(stored["session"]["updatedAt"], "2026-12-15T10:00:00Z");
    let keys: Vec<_> = stored["items"]["i"].as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        ["status", "createdAt", "kind", "title", "updatedAt", "seq"]
    );
}

#[tokio::test]
async fn an_item_keeps_the_time_it_was_created_and_one_without_never_gets_it() {
    const CREATED: &str = "2026-12-15T09:00:00Z";
    let board = harness_with(&json!({
        "timed": {"kind": "action", "status": "open", "createdAt": CREATED},
        "untimed": {"kind": "action", "status": "open"},
    }));

    for change in [
        json!({"title": "x", "createdAt": "then"}),
        json!({"status": "done"}),
        json!({"status": "open"}),
    ] {
        for (id, created) in [("timed", json!(CREATED)), ("untimed", json!(null))] {
            let path = format!("/api/sessions/s/items/{id}");
            let reply = board.patch(&path, &change).await;
            assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
            assert_eq!(reply.json()["createdAt"], created, "{id} {change}");
            let stored = board.read_board("s");
            assert_eq!(stored["items"][id]["createdAt"], created, "{id} {change}");
        }
    }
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
        "session none has no board; a session gets one when it is started with `agent-board launch`"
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
async fn a_phase_that_is_no_id_as_text_is_refused_and_nothing_is_written() {
    let board = harness_with(&json!({"i": {"kind": "action", "phase": "7"}}));
    let before = board.read_board("s");
    let message = "phase must be the id of a phase as text, one line, not empty and at most 80 characters, or null to take it off";
    for phase in [
        json!(63),
        json!(true),
        json!(["63"]),
        json!({"id": "63"}),
        json!(""),
        json!("  "),
        json!("6\n3"),
        json!("6\r3"),
        json!("6\u{2028}3"),
        json!("a".repeat(81)),
    ] {
        for item in ["i", "new"] {
            let reply = board
                .patch(
                    &format!("/api/sessions/s/items/{item}"),
                    &json!({"title": "After", "phase": phase}),
                )
                .await;
            assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{phase}");
            assert_eq!(reply.error(), message);
        }
        assert_eq!(board.read_board("s"), before, "{phase}");
    }
}

#[tokio::test]
async fn an_item_of_any_kind_can_name_its_phase_without_the_space_around_it() {
    let board = harness_with(&json!({}));
    let longest = "ż".repeat(80);
    for (kind, phase, stored) in [
        ("action", "63", "63"),
        ("decision", " 2b \n", "2b"),
        ("pr", longest.as_str(), longest.as_str()),
        ("waiting", "the last one", "the last one"),
    ] {
        let reply = board
            .patch(
                &format!("/api/sessions/s/items/{kind}"),
                &json!({"kind": kind, "phase": phase}),
            )
            .await;

        assert_eq!(reply.status, StatusCode::OK, "{kind}");
        assert_eq!(reply.json()["phase"], stored);
        assert_eq!(board.read_board("s")["items"][kind]["phase"], stored);
    }
}

#[tokio::test]
async fn a_phase_stays_until_a_write_of_null_takes_it_off() {
    let board = harness_with(&json!({"i": {"kind": "action", "phase": "63"}}));

    let written = board
        .patch("/api/sessions/s/items/i", &json!({"title": "x"}))
        .await;
    assert_eq!(written.json()["phase"], "63");

    let taken_off = board
        .patch("/api/sessions/s/items/i", &json!({"phase": null}))
        .await;
    assert_eq!(taken_off.status, StatusCode::OK);
    assert!(taken_off.json().get("phase").is_none());
    assert!(board.read_board("s")["items"]["i"].get("phase").is_none());
}

#[tokio::test]
async fn a_task_that_is_no_id_as_text_is_refused_and_nothing_is_written() {
    let board = harness_with(&json!({"i": {"kind": "action", "phase": "7", "task": "13"}}));
    let before = board.read_board("s");
    let message = "task must be the id of a task as text, one line, not empty and at most 80 characters, or null to take it off";
    for task in [
        json!(13),
        json!(true),
        json!(["13"]),
        json!({"id": "13"}),
        json!(""),
        json!("  "),
        json!("1\n3"),
        json!("1\r3"),
        json!("1\u{2028}3"),
        json!("a".repeat(81)),
    ] {
        for item in ["i", "new"] {
            let reply = board
                .patch(
                    &format!("/api/sessions/s/items/{item}"),
                    &json!({"title": "After", "task": task}),
                )
                .await;
            assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{task}");
            assert_eq!(reply.error(), message);
        }
        assert_eq!(board.read_board("s"), before, "{task}");
    }
}

#[tokio::test]
async fn an_item_of_any_kind_can_name_its_task_without_the_space_around_it() {
    let board = harness_with(&json!({}));
    let longest = "ż".repeat(80);
    for (kind, task, stored) in [
        ("action", "13", "13"),
        ("decision", " 2b \n", "2b"),
        ("pr", longest.as_str(), longest.as_str()),
        ("waiting", "the last one", "the last one"),
    ] {
        let reply = board
            .patch(
                &format!("/api/sessions/s/items/{kind}"),
                &json!({"kind": kind, "phase": "63", "task": task}),
            )
            .await;

        assert_eq!(reply.status, StatusCode::OK, "{kind}");
        assert_eq!(reply.json()["task"], stored);
        assert_eq!(board.read_board("s")["items"][kind]["task"], stored);
    }
}

#[tokio::test]
async fn a_task_stays_until_a_write_of_null_takes_it_off() {
    let board = harness_with(&json!({"i": {"kind": "action", "phase": "63", "task": "13"}}));

    let written = board
        .patch("/api/sessions/s/items/i", &json!({"title": "x"}))
        .await;
    assert_eq!(written.json()["task"], "13");

    let taken_off = board
        .patch("/api/sessions/s/items/i", &json!({"task": null}))
        .await;
    assert_eq!(taken_off.status, StatusCode::OK);
    assert!(taken_off.json().get("task").is_none());
    let stored = board.read_board("s");
    assert!(stored["items"]["i"].get("task").is_none());
    assert_eq!(stored["items"]["i"]["phase"], "63");
}

#[tokio::test]
async fn a_task_is_stored_on_an_item_without_a_phase() {
    let board = harness_with(&json!({}));

    let reply = board
        .patch(
            "/api/sessions/s/items/i",
            &json!({"kind": "action", "task": "13"}),
        )
        .await;

    assert_eq!(reply.status, StatusCode::OK);
    let stored = board.read_board("s");
    assert_eq!(stored["items"]["i"]["task"], "13");
    assert!(stored["items"]["i"].get("phase").is_none());
}

#[tokio::test]
async fn a_bad_task_beside_a_good_phase_writes_neither() {
    let board = harness_with(&json!({"i": {"kind": "action"}}));
    let before = board.read_board("s");

    let reply = board
        .patch(
            "/api/sessions/s/items/i",
            &json!({"phase": "63", "task": 13}),
        )
        .await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(board.read_board("s"), before);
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
async fn a_link_must_say_what_it_leads_to_except_on_pull_requests() {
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
    let shown = board.get("/api/sessions/s").await;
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
    assert_eq!(events[0]["seen"], json!(null));
}

#[tokio::test]
async fn a_write_that_leaves_an_input_open_confirms_nothing() {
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
async fn an_agent_marks_an_open_action_done_and_it_is_recorded_as_a_tick() {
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

fn report() -> Value {
    json!({
        "kind": "report",
        "status": "open",
        "title": "Tests are green",
        "body": "All **412** pass.",
        "seq": 9,
    })
}

#[tokio::test]
async fn a_report_is_stored_as_written_and_says_that_it_is_a_warning() {
    let board = harness_with(&json!({}));
    let body = "# Done\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";

    let reply = board
        .patch(
            "/api/sessions/s/items/r",
            &json!({"kind": "report", "title": "Done", "body": body, "tone": "warning"}),
        )
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    let stored = &board.read_board("s")["items"]["r"];
    assert_eq!(stored["status"], "open");
    assert_eq!(stored["body"], body);
    assert_eq!(stored["tone"], "warning");
}

#[tokio::test]
async fn a_report_that_breaks_the_rule_is_refused_and_nothing_is_written() {
    let board = harness_with(&json!({"old": report()}));
    let before = board.read_board("s");
    for (item, fields, reason) in [
        (
            "new",
            json!({"kind": "report", "title": "Done"}),
            "the body is a string",
        ),
        (
            "new",
            json!({"kind": "report", "title": "Two\nlines", "body": "Text"}),
            "the title is one line",
        ),
        (
            "old",
            json!({"body": " \n"}),
            "the body is not only white space",
        ),
        (
            "old",
            json!({"body": "x".repeat(8001)}),
            "the body is at most 8000 characters",
        ),
        (
            "old",
            json!({"tone": "loud"}),
            "the tone, when given, is \"warning\" or null",
        ),
    ] {
        let path = format!("/api/sessions/s/items/{item}");
        let reply = board.patch(&path, &fields).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{reason}");
        assert!(reply.error().ends_with(reason), "{}", reply.error());
    }
    assert_eq!(board.read_board("s"), before);
}

#[tokio::test]
async fn a_report_takes_a_reply_and_the_user_can_take_an_unsent_one_back() {
    let board = harness_with(&json!({"r": report()}));
    let path = "/api/sessions/s/items/r/user";

    let replied = board.post(path, &json!({"answer": "Ship it"})).await;
    assert_eq!(replied.status, StatusCode::OK, "{}", replied.text());
    assert_eq!(replied.json()["user"]["answer"], "Ship it");
    assert_eq!(replied.json()["pending"], true);
    assert_eq!(replied.json()["status"], "open");

    let taken_back = board.post(path, &json!({"answer": null})).await;
    assert_eq!(taken_back.status, StatusCode::OK, "{}", taken_back.text());
    assert!(taken_back.json().get("pending").is_none());
    assert_eq!(taken_back.json()["status"], "open");
}

#[tokio::test]
async fn a_report_cannot_be_ticked_and_a_finished_one_takes_no_reply() {
    let mut finished = report();
    finished["status"] = json!("done");
    let board = harness_with(&json!({"r": report(), "finished": finished}));
    let before = board.read_board("s");
    for (item, given, reason) in [
        (
            "r",
            json!({"done": true}),
            "item r is a report, so it cannot be marked done",
        ),
        (
            "r",
            json!({"done": true, "answer": "Ship it"}),
            "item r is a report, so it cannot be marked done",
        ),
        (
            "finished",
            json!({"answer": "Ship it"}),
            "item finished is no open report, so it takes no reply",
        ),
    ] {
        let path = format!("/api/sessions/s/items/{item}/user");
        let reply = board.post(&path, &given).await;
        assert_eq!(reply.status, StatusCode::CONFLICT, "{given}");
        assert_eq!(reply.error(), reason);
    }
    assert_eq!(board.read_board("s"), before);
    assert_eq!(board.events().len(), 0);
}

#[tokio::test]
async fn closing_a_report_records_that_it_was_read_without_its_body() {
    let board = harness_with(&json!({"r": report()}));

    let reply = board
        .post("/api/sessions/s/items/r/user", &json!({"close": true}))
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    let closed = reply.json();
    assert_eq!(closed["status"], "done");
    assert!(closed["resolvedAt"].is_string());
    assert!(closed.get("note").is_none());
    assert!(closed.get("user").is_none());
    let events = board.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["event"], "report_read");
    assert_eq!(events[0]["item"], "r");
    assert!(!json!(events).to_string().contains("412"));
}

#[tokio::test]
async fn one_item_is_read_whole_and_an_unknown_one_is_a_404() {
    let mut finished = report();
    finished["status"] = json!("done");
    let board = harness_with(&json!({"r": finished}));

    let reply = board.get("/api/sessions/s/items/r").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["id"], "r");
    assert_eq!(reply.json()["body"], "All **412** pass.");

    let unknown = board.get("/api/sessions/s/items/ghost").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.error(), "no item ghost on this board");
    let no_session = board.get("/api/sessions/ghost/items/r").await;
    assert_eq!(no_session.status, StatusCode::NOT_FOUND);
}
