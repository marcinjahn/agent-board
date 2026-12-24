//! Requests to deploy a pull request, as the userscript makes them, and the hub that takes them.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;

use common::*;
use serde_json::{Value, json};

const REPO: &str = "acme-garden-search";
const ITEM: &str = "deploy-acme-garden-search-412";

/// The pull request that most tests ask to be deployed.
fn pull() -> String {
    pull_url(REPO, 412)
}

fn deploy_status(board: &Board, url: &str) -> (u16, Value) {
    board
        .http("GET", &format!("/api/deploy-requests?url={url}"), None)
        .expect("the server answers")
}

fn requested(board: &Board, url: &str) -> (u16, Value) {
    board.request_deploy(url).expect("the server answers")
}

mod deploy_requests {
    use super::*;

    #[test]
    fn a_request_lands_on_the_hub_as_a_row() {
        let board = Board::serving();
        board.make_hub("hub");

        let (status, reply) = requested(&board, &pull_url("acme-garden-search", 412));

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "hub");
        assert_eq!(reply["hubListening"], true);
        let item = board.board_item("hub", ITEM);
        for (key, value) in [
            ("kind", json!("deploy")),
            ("repo", json!("acme-garden-search")),
            ("number", json!(412)),
            ("url", json!(pull_url("acme-garden-search", 412))),
            ("status", json!("open")),
            ("deployState", json!("requested")),
        ] {
            assert_eq!(item[key], value, "{key} of {item}");
        }
    }

    #[test]
    fn a_pull_request_url_with_a_path_after_the_number_is_taken() {
        let board = Board::serving();
        board.make_hub("hub");

        let (status, reply) = requested(&board, &format!("{}/files?w=1", pull()));

        assert_eq!(status, 200);
        assert_eq!(reply["item"]["url"], json!(pull()));
    }

    #[test]
    fn a_request_goes_to_the_hub_written_to_last() {
        let board = Board::serving();
        board.make_hub("hub-a");
        board.make_hub("hub-b");
        board.item(
            "hub-a",
            "note",
            &json!({"kind": "action", "title": "still here"}),
        );

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["session"], "hub-a");
    }

    #[test]
    fn a_hub_takes_a_request_while_it_handles_another() {
        let board = Board::serving();
        board.make_hub("hub");
        requested(&board, &pull_url(REPO, 1));

        let (status, reply) = requested(&board, &pull_url(REPO, 2));

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "hub");
        assert_eq!(reply["hubListening"], true);
    }

    #[test]
    fn a_request_is_refused_once_the_hub_has_ended() {
        let board = Board::serving();
        board.make_hub("hub");
        board.make_ended("hub");

        assert_eq!(requested(&board, &pull()).0, 503);
    }

    #[test]
    fn the_status_names_the_deployment_written_to_last_when_two_boards_hold_the_pull_request() {
        let board = Board::serving();
        board.make_hub("hub-b");
        board.make_hub("hub-a");
        board.item(
            "hub-b",
            ITEM,
            &json!({"kind": "deploy", "url": pull(), "deployState": "failed"}),
        );
        board.item(
            "hub-a",
            ITEM,
            &json!({"kind": "deploy", "url": pull(), "deployState": "deploying"}),
        );

        let (_, reply) = deploy_status(&board, &pull());

        assert_eq!(reply["session"], "hub-a");
        assert_eq!(reply["item"]["deployState"], "deploying");
    }

    #[test]
    fn a_request_is_refused_without_a_hub() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 503);
        assert!(
            reply["error"]
                .as_str()
                .is_some_and(|error| error.contains("no deploy hub can be reached")),
            "{reply}"
        );
    }

    #[test]
    fn a_request_is_refused_by_a_running_hub_that_cannot_be_typed_into() {
        let board = Board::serving();
        board.session("hub", &json!({"acceptsDeployRequests": true}));
        board.make_live("hub");

        assert_eq!(requested(&board, &pull()).0, 503);
    }

    #[test]
    fn a_request_is_refused_by_an_archived_hub() {
        let board = Board::serving();
        board.make_hub("hub");
        board.api(
            "POST",
            "sessions/hub/archived",
            Some(&json!({"archived": true})),
        );

        assert_eq!(requested(&board, &pull()).0, 503);
    }

    #[test]
    fn a_request_for_another_owner_is_refused() {
        let board = Board::serving();
        board.make_hub("hub");

        let (status, reply) = requested(
            &board,
            "https://github.com/someone-else/acme-garden-search/pull/412",
        );

        assert_eq!(status, 403);
        assert!(
            reply["error"]
                .as_str()
                .is_some_and(|error| error.contains("someone-else")),
            "{reply}"
        );
    }

    #[test]
    fn a_request_for_something_other_than_a_pull_request_is_refused() {
        let board = Board::serving();
        board.make_hub("hub");

        for url in [
            json!("https://github.com/acmegroup/repo/issues/3"),
            json!("not a url"),
            Value::Null,
        ] {
            let (status, _) = board
                .http("POST", "/api/deploy-requests", Some(&json!({"url": url})))
                .expect("the server answers");
            assert_eq!(status, 400, "url {url}");
        }
    }

    #[test]
    fn a_second_request_while_the_deployment_is_under_way_changes_nothing() {
        let board = Board::serving();
        board.make_hub("hub");
        requested(&board, &pull());
        board.item("hub", ITEM, &json!({"deployState": "deploying"}));
        let before = board.board_item("hub", ITEM);

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["item"]["deployState"], "deploying");
        assert_eq!(board.board_item("hub", ITEM), before);
    }

    #[test]
    fn a_pull_request_whose_deployment_failed_can_be_requested_again() {
        let board = Board::serving();
        board.make_hub("hub");
        requested(&board, &pull());
        board.item("hub", ITEM, &json!({"deployState": "failed"}));

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["item"]["deployState"], "requested");
    }

    #[test]
    fn the_status_of_a_requested_deployment_can_be_read() {
        let board = Board::serving();
        board.make_hub("hub");
        requested(&board, &pull());

        let (status, reply) = deploy_status(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "hub");
        assert_eq!(reply["item"]["deployState"], "requested");
    }
}

mod a_request_left_on_a_hub_that_no_longer_takes_requests {
    use super::*;

    /// (session, deployState, status) of the pull request's item on every board that has one.
    fn deployments(board: &Board) -> Vec<(String, String, String)> {
        let page = board.api("GET", "board", None);
        let mut found: Vec<_> = page["sessions"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|session| {
                session["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|item| item["id"] == ITEM)
                    .map(|item| {
                        let text = |value: &Value| value.as_str().expect("a string").to_owned();
                        (
                            text(&session["id"]),
                            text(&item["deployState"]),
                            text(&item["status"]),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        found.sort();
        found
    }

    fn expected(entries: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
        entries
            .iter()
            .map(|&(session, state, status)| {
                (session.to_owned(), state.to_owned(), status.to_owned())
            })
            .collect()
    }

    /// A request to the hub `old`, the only one, which could not be typed into it.
    fn request_that_failed(board: &Board) {
        board.make_hub("old");
        requested(board, &pull());
        let failed = board.wait_for_events("typed_failed", 1, REPORT_TIMEOUT);
        assert_eq!(failed.len(), 1, "{failed:?}");
    }

    /// Stores the failed request as one that was typed into the hub.
    fn make_told(board: &Board) {
        let file = board.board_file("old");
        let mut stored: Value =
            serde_json::from_slice(&fs::read(&file).expect("the board file")).expect("JSON");
        let typed = &mut stored["deliveries"][format!("{ITEM}#request")]["typed"];
        assert_eq!(typed.take(), "failed");
        *typed = json!("sent");
        fs::write(&file, stored.to_string()).expect("the board file is written");
    }

    fn archive(board: &Board) {
        board.api(
            "POST",
            "sessions/old/archived",
            Some(&json!({"archived": true})),
        );
    }

    #[test]
    fn is_taken_over_by_another_hub_once_its_own_has_ended() {
        let board = Board::serving();
        request_that_failed(&board);
        board.make_ended("old");
        board.make_hub("new");

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "new");
        assert_eq!(reply["item"]["deployState"], "requested");
        assert_eq!(
            deployments(&board),
            expected(&[
                ("new", "requested", "open"),
                ("old", "cancelled", "dropped")
            ])
        );
    }

    #[test]
    fn is_taken_over_when_its_running_hub_was_never_told_of_it() {
        let board = Board::serving();
        request_that_failed(&board);
        archive(&board);
        board.make_hub("new");

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["session"], "new");
        assert_eq!(
            deployments(&board),
            expected(&[
                ("new", "requested", "open"),
                ("old", "cancelled", "dropped")
            ])
        );
    }

    #[test]
    fn stays_with_a_running_hub_that_was_told_of_it() {
        let board = Board::serving();
        request_that_failed(&board);
        make_told(&board);
        archive(&board);
        board.make_hub("new");

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "old");
        assert_eq!(
            deployments(&board),
            expected(&[("old", "requested", "open")])
        );
    }

    #[test]
    fn stays_with_a_running_hub_that_read_it_with_show() {
        let board = Board::serving();
        request_that_failed(&board);
        board.show("old");
        archive(&board);
        board.make_hub("new");

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "old");
        assert_eq!(
            deployments(&board),
            expected(&[("old", "requested", "open")])
        );
    }

    #[test]
    fn stays_as_it_is_while_no_other_hub_takes_requests() {
        let board = Board::serving();
        request_that_failed(&board);
        board.make_ended("old");

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "old");
        assert_eq!(reply["hubListening"], false);
        assert_eq!(
            deployments(&board),
            expected(&[("old", "requested", "open")])
        );
    }
}
