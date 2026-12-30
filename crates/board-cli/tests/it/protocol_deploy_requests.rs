//! Requests to deploy a pull request, as the userscript makes them, and the hub that takes them.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use crate::common::*;
use serde_json::{Value, json};

const REPO: &str = "acme-garden-search";

/// The pull request that most tests ask to be deployed.
fn pull() -> String {
    pull_url(REPO, 412)
}

/// The id of its entry.
fn entry() -> String {
    entry_id(&pull())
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
        let item = board.board_item("hub", &entry());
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
    fn a_request_goes_to_the_hub_accepted_last_whichever_was_written_to_last() {
        let board = Board::serving();
        board.make_hub("hub-a");
        board.make_hub("hub-b");
        board.item(
            "hub-a",
            "note",
            &json!({"kind": "action", "title": "still here"}),
        );

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["session"], "hub-b");
        assert!(wait_until(REPORT_TIMEOUT, || {
            board.typed_into("hub-b").len() == 1
        }));
        assert_eq!(board.typed_into("hub-a"), [""; 0]);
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
    fn a_request_is_refused_once_the_hub_has_ended_and_waits_for_the_next() {
        let board = Board::serving();
        board.make_hub("hub");
        board.make_ended("hub");

        assert_eq!(requested(&board, &pull()).0, 503);

        let (status, reply) = deploy_status(&board, &pull());
        assert_eq!(status, 200);
        assert_eq!(reply["item"]["deployState"], "requested");
        assert_eq!(reply["hubListening"], false);
    }

    #[test]
    fn the_status_names_the_accepted_hub_when_two_hubs_worked_on_the_pull_request() {
        let board = Board::serving();
        for (hub, state) in [("hub-b", "failed"), ("hub-a", "deploying")] {
            board.make_hub(hub);
            board.sb_ok_as(hub, &["deployment", "add", "--session", hub, &pull()]);
            board.deployment_state(hub, &entry(), state);
        }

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
                .is_some_and(|error| error.contains("/deploy-hub")),
            "{reply}"
        );
    }

    #[test]
    fn a_request_is_refused_by_a_running_hub_that_cannot_be_typed_into() {
        let board = Board::serving();
        board.session("hub", &json!({"views": ["deployments"]}));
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
        board.wait_for_events("typed_sent", 1, REPORT_TIMEOUT);
        board.deployment_state("hub", &entry(), "deploying");
        let before = board.board_item("hub", &entry());

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["item"]["deployState"], "deploying");
        assert_eq!(board.board_item("hub", &entry()), before);
    }

    #[test]
    fn a_pull_request_whose_deployment_failed_can_be_requested_again() {
        let board = Board::serving();
        board.make_hub("hub");
        requested(&board, &pull());
        board.deployment_state("hub", &entry(), "failed");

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
                    .filter(|item| item["id"] == entry())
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

    /// A request that was typed into the hub `old`, the only one, and not confirmed.
    fn request_typed_into_old(board: &Board) {
        board.make_hub("old");
        requested(board, &pull());
        assert!(wait_until(REPORT_TIMEOUT, || {
            board.typed_into("old").len() == 1
        }));
    }

    /// The request is on the board of the hub `new` alone, and was typed into it.
    fn assert_new_has_it(board: &Board) {
        assert_eq!(
            deployments(board),
            expected(&[("new", "requested", "open")])
        );
        assert!(wait_until(REPORT_TIMEOUT, || {
            matches!(board.typed_into("new").as_slice(), [line] if line.contains(&pull()))
        }));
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
        request_typed_into_old(&board);
        board.make_ended("old");
        board.make_hub("new");

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "new");
        assert_eq!(reply["item"]["deployState"], "requested");
        assert_new_has_it(&board);
    }

    #[test]
    fn is_taken_over_when_its_running_hub_is_archived_and_another_accepted() {
        let board = Board::serving();
        request_typed_into_old(&board);
        archive(&board);
        board.make_hub("new");

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["session"], "new");
        assert_new_has_it(&board);
    }

    #[test]
    fn stays_with_a_running_hub_until_the_owner_accepts_another() {
        let board = Board::serving();
        request_typed_into_old(&board);
        board.run_session("new");
        board.sb_ok_as("new", &["deployment", "hub", "--session", "new"]);

        let (status, reply) = requested(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "old");
        assert_eq!(
            deployments(&board),
            expected(&[("old", "requested", "open")])
        );
        assert_eq!(board.typed_into("new"), [""; 0]);

        board.accept_hub("new");
        assert_new_has_it(&board);
    }

    #[test]
    fn stays_as_it_is_while_no_other_hub_takes_requests() {
        let board = Board::serving();
        request_typed_into_old(&board);
        board.make_ended("old");

        assert_eq!(requested(&board, &pull()).0, 503);

        let (status, reply) = deploy_status(&board, &pull());
        assert_eq!(status, 200);
        assert_eq!(reply["session"], "old");
        assert_eq!(reply["hubListening"], false);
        assert_eq!(
            deployments(&board),
            expected(&[("old", "requested", "open")])
        );
    }
}
