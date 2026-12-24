//! How sessions, the page and the deploy userscript write to the board through the board server.

mod common;

use common::*;
use serde_json::{Value, json};

mod board_writes {
    use super::*;

    /// Writes through the `session` command, which the server answers for.
    fn write_session(board: &Board, sid: &str, fields: &Value) {
        board.sb_ok(&["session", sid, &fields.to_string()]);
    }

    #[test]
    fn session_and_item_fields_are_stored_and_read_back() {
        let board = Board::serving();
        write_session(
            &board,
            "s1",
            &json!({
                "title": "updating icons",
                "goal": "new icon set",
                "state": "working",
                "now": "drawing",
            }),
        );
        board.item(
            "s1",
            "merge-pr-1",
            &json!({"kind": "action", "title": "Merge #1", "order": 1}),
        );

        let shown = board.show("s1");

        for (key, value) in [
            ("id", "s1"),
            ("title", "updating icons"),
            ("goal", "new icon set"),
            ("state", "working"),
            ("now", "drawing"),
        ] {
            assert_eq!(shown[key], value, "{key}");
        }
        let items = shown["items"].as_array().expect("a list of items");
        assert_eq!(items.len(), 1);
        for (key, value) in [
            ("id", "merge-pr-1"),
            ("kind", "action"),
            ("title", "Merge #1"),
            ("status", "open"),
        ] {
            assert_eq!(items[0][key], value, "{key}");
        }
    }

    #[test]
    fn a_write_changes_only_the_fields_it_holds() {
        let board = Board::serving();
        write_session(&board, "s1", &json!({"title": "first", "goal": "the goal"}));
        board.item(
            "s1",
            "a",
            &json!({"kind": "action", "title": "Do it", "why": "because"}),
        );

        write_session(&board, "s1", &json!({"title": "second"}));
        board.item("s1", "a", &json!({"why": "changed"}));

        let shown = board.show("s1");
        assert_eq!(shown["title"], "second");
        assert_eq!(shown["goal"], "the goal");
        assert_eq!(shown["items"][0]["title"], "Do it");
        assert_eq!(shown["items"][0]["why"], "changed");
    }

    #[test]
    fn fields_the_server_derives_cannot_be_written_by_a_session() {
        let board = Board::serving();
        write_session(
            &board,
            "s1",
            &json!({
                "title": "t",
                "id": "other",
                "items": [],
                "needsYou": 7,
                "live": "yes",
                "listening": "yes",
                "unconfirmed": 7,
                "unwatched": "yes",
                "unreadable": "yes",
                "controllable": true,
                "location": "cage",
                "cwd": "/elsewhere",
                "updatedAt": "2000-01-01T00:00:00Z",
            }),
        );
        board.item(
            "s1",
            "a",
            &json!({
                "kind": "action",
                "title": "Do it",
                "id": "b",
                "user": {"done": true},
                "pending": true,
                "unconfirmed": true,
                "updatedAt": "2000-01-01T00:00:00Z",
            }),
        );

        let shown = board.show("s1");

        assert_eq!(shown["id"], "s1");
        assert_eq!(shown["needsYou"], 1);
        assert_eq!(shown["unconfirmed"], 0);
        assert!(shown["live"].is_boolean(), "live: {}", shown["live"]);
        assert_eq!(shown["listening"], false);
        assert_eq!(shown["unwatched"], false);
        assert!(shown.get("unreadable").is_none());
        assert_eq!(shown["controllable"], false);
        assert!(shown.get("location").is_none());
        assert!(shown.get("cwd").is_none());
        assert_ne!(shown["updatedAt"], "2000-01-01T00:00:00Z");
        let item = &shown["items"][0];
        assert!(item.get("pending").is_none());
        assert!(item.get("unconfirmed").is_none());
        assert_eq!(item["id"], "a");
        assert!(item.get("user").is_none());
        assert_ne!(item["updatedAt"], "2000-01-01T00:00:00Z");
    }

    #[test]
    fn needs_you_counts_open_actions_and_decisions_not_yet_handed_back() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        board.item("s1", "act", &json!({"kind": "action", "title": "a"}));
        board.item("s1", "pick", &json!({"kind": "decision", "title": "b"}));
        board.item("s1", "handled", &json!({"kind": "action", "title": "c"}));
        board.item(
            "s1",
            "closed",
            &json!({"kind": "action", "title": "d", "status": "done"}),
        );
        board.item("s1", "pr", &json!({"kind": "pr", "title": "e"}));
        board.hand_back("s1", "handled", &json!({"done": true}));

        assert_eq!(board.show("s1")["needsYou"], 2);
    }

    #[test]
    fn resolved_at_is_set_when_an_item_leaves_open_and_cleared_when_it_reopens() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        board.item("s1", "a", &json!({"kind": "action", "title": "a"}));

        board.item("s1", "a", &json!({"status": "dropped"}));
        assert!(board.board_item("s1", "a").get("resolvedAt").is_some());

        board.item("s1", "a", &json!({"status": "open"}));
        assert!(board.board_item("s1", "a").get("resolvedAt").is_none());
    }

    #[test]
    fn options_the_page_cannot_draw_are_refused_and_leave_the_item_as_it_was() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        let options = json!([{"label": "A", "detail": "first"}, {"label": "B"}]);
        board.item(
            "s1",
            "pick",
            &json!({"kind": "decision", "title": "Pick", "options": options}),
        );

        for options in [
            json!(["A", "B"]),
            json!([{"detail": "no label"}]),
            json!([{"label": " "}]),
            json!([{"label": "A", "detail": 1}]),
            json!("A"),
        ] {
            let write = json!({"title": "Changed", "options": options});

            let output = board.sb(&["item", "--session", "s1", "pick", &write.to_string()]);

            assert_ne!(output.code, Some(0), "options {options}");
            assert!(
                output.stderr.contains(
                    r#"options must be a list of {"label": "...", "detail": "..."} objects"#
                ),
                "options {options}: {}",
                output.stderr
            );
        }

        let item = board.board_item("s1", "pick");
        assert_eq!(item["title"], "Pick");
        assert_eq!(item["options"], options);
    }

    #[test]
    fn a_link_that_is_not_named_is_refused_unless_it_is_of_a_pull_request_item() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));

        let write = json!({
            "kind": "action",
            "title": "Edit it",
            "url": "https://example.com/d/1",
        });
        let output = board.sb(&["item", "--session", "s1", "edit", &write.to_string()]);
        board.item(
            "s1",
            "pr-412",
            &json!({
                "kind": "pr",
                "title": "Fix",
                "url": pull_url("acme-garden-search", 412),
            }),
        );

        assert_ne!(output.code, Some(0));
        assert!(
            output
                .stderr
                .contains("say in linkLabel what the url leads to"),
            "{}",
            output.stderr
        );
        let ids: Vec<Value> = board.show("s1")["items"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["id"].clone())
            .collect();
        assert_eq!(ids, [json!("pr-412")]);
    }

    #[test]
    fn a_named_link_is_stored_and_its_item_can_be_written_to_without_naming_it_again() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        board.item(
            "s1",
            "edit",
            &json!({
                "kind": "action",
                "title": "Edit it",
                "url": "https://example.com/d/1",
                "linkLabel": "Dashboard",
            }),
        );

        board.item("s1", "edit", &json!({"url": "https://example.com/d/2"}));

        assert_eq!(
            board.board_item("s1", "edit")["url"],
            "https://example.com/d/2"
        );
    }

    // Covered by `board_commands::an_item_on_a_session_without_a_board_is_refused`, which asserts
    // the exit status 1 and the message "session missing has no board yet" in a snapshot.

    #[test]
    fn the_user_input_is_recorded_with_its_time() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        board.item(
            "s1",
            "pick",
            &json!({"kind": "decision", "title": "Pick one"}),
        );

        board.hand_back("s1", "pick", &json!({"answer": "the second"}));

        let user = &board.board_item("s1", "pick")["user"];
        assert_eq!(user["answer"], "the second");
        let at = user["at"].as_str().expect("a time");
        assert!(is_utc_time(at), "at: {at}");
    }

    #[test]
    fn input_for_an_unknown_item_is_refused() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));

        let answer = board.http(
            "POST",
            "/api/sessions/s1/items/nope/user",
            Some(&json!({"done": true})),
        );

        assert_eq!(
            answer,
            Some((404, json!({"error": "no item nope on this board"})))
        );
    }

    #[test]
    fn the_board_lists_every_session() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        board.session("s2", &json!({"title": "test session"}));

        let listed = board.api("GET", "board", None);

        let ids: Vec<&Value> = listed["sessions"]
            .as_array()
            .expect("a list of sessions")
            .iter()
            .map(|session| &session["id"])
            .collect();
        assert_eq!(ids, ["s1", "s2"]);
    }

    /// Whether `text` has the shape `YYYY-MM-DDTHH:MM:SSZ`.
    fn is_utc_time(text: &str) -> bool {
        const SHAPE: &[u8; 20] = b"dddd-dd-ddTdd:dd:ddZ";
        text.len() == SHAPE.len()
            && text.bytes().zip(SHAPE).all(|(byte, shape)| match shape {
                b'd' => byte.is_ascii_digit(),
                _ => byte == *shape,
            })
    }
}

mod request_guards {
    use super::*;

    #[test]
    fn writes_must_be_json() {
        let board = Board::serving();

        let answer = board.http_raw(
            "PATCH",
            "/api/sessions/s1",
            &[("Content-Type", "text/plain")],
            r#"{"title": "t"}"#,
        );

        assert_eq!(
            answer,
            Some((415, json!({"error": "send application/json"})))
        );
    }

    #[test]
    fn a_watcher_that_does_not_name_itself_is_refused() {
        let board = Board::serving();

        for body in [
            json!({}),
            json!({"wait": 1}),
            json!({"watcher": ""}),
            json!({"watcher": 7, "start": true}),
        ] {
            let answer = board.http("POST", "/api/sessions/s1/input", Some(&body));

            assert_eq!(
                answer,
                Some((400, json!({"error": "name the watcher in `watcher`"}))),
                "body {body}"
            );
        }
    }

    #[test]
    fn requests_under_another_host_name_are_refused() {
        let board = Board::serving();
        let host = format!("evil.example:{}", board.port);

        let answer = board.http_raw(
            "GET",
            "/api/board",
            &[("Content-Type", "application/json"), ("Host", &host)],
            "",
        );

        assert_eq!(answer.map(|(status, _)| status), Some(403));
    }
}
