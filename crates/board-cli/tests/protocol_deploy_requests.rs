//! Requests to deploy a pull request, as the userscript makes them, and the hub that takes them.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use common::*;
use serde_json::{Value, json};

const REPO: &str = "acme-garden-search";
const ITEM: &str = "deploy-acme-garden-search-412";

/// The pull request that most tests ask to be deployed.
fn pull() -> String {
    pull_url(REPO, 412)
}

fn reported_as_requested(url: &str) -> Output {
    let id = url.rsplit('/').nth(2).expect("a repository in the URL");
    let number = url.rsplit('/').next().expect("a number in the URL");
    Output::of(0, &format!("deploy-{id}-{number}: requested {url}\n"))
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
    fn a_request_lands_on_the_listening_hub_and_its_watcher_reports_it() {
        let board = Board::serving();
        let mut hub = board.make_hub("hub");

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
        assert_eq!(
            hub.result(REPORT_TIMEOUT),
            Some(Output::of(
                0,
                &format!(
                    "deploy-acme-garden-search-412: requested {}\n",
                    pull_url("acme-garden-search", 412)
                )
            ))
        );
    }

    #[test]
    fn a_pull_request_url_with_a_path_after_the_number_is_taken() {
        let board = Board::serving();
        let _hub = board.make_hub("hub");

        let (status, reply) = requested(&board, &format!("{}/files?w=1", pull()));

        assert_eq!(status, 200);
        assert_eq!(reply["item"]["url"], json!(pull()));
    }

    #[test]
    fn a_request_goes_to_the_listening_hub_written_to_last() {
        let board = Board::serving();
        let _hub_a = board.make_hub("hub-a");
        let _hub_b = board.make_hub("hub-b");
        board.item(
            "hub-a",
            "note",
            &json!({"kind": "action", "title": "still here"}),
        );

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["session"], "hub-a");
    }

    #[test]
    fn a_request_goes_to_a_hub_that_listens_before_one_between_two_watchers() {
        let board = Board::serving();
        let _hub_b = board.make_hub("hub-b");
        board.make_hub_between_watchers("hub-a");
        board.item(
            "hub-a",
            "note",
            &json!({"kind": "action", "title": "written to last"}),
        );

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["session"], "hub-b");
    }

    #[test]
    fn a_request_is_taken_while_the_hub_handles_what_its_watcher_reported() {
        let board = Board::serving();
        let mut hub = board.make_hub("hub");
        requested(&board, &pull_url(REPO, 1));
        assert_eq!(
            hub.result(REPORT_TIMEOUT),
            Some(reported_as_requested(&pull_url(REPO, 1)))
        );
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);

        let (status, reply) = requested(&board, &pull_url(REPO, 2));

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "hub");
        assert_eq!(reply["hubListening"], true);
    }

    #[test]
    fn a_request_is_refused_once_a_hub_between_two_watchers_has_ended() {
        let board = Board::serving();
        board.make_hub_between_watchers("hub");
        board.make_ended("hub");

        assert_eq!(requested(&board, &pull()).0, 503);
    }

    #[test]
    fn the_status_names_the_deployment_written_to_last_when_two_boards_hold_the_pull_request() {
        let board = Board::serving();
        let _hub_b = board.make_hub("hub-b");
        let _hub_a = board.make_hub("hub-a");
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
    fn a_request_is_refused_once_the_hub_watcher_was_stopped() {
        let board = Board::serving();
        board.session("hub", &json!({"acceptsDeployRequests": true}));
        let mut watcher = board.start_listening_watcher("hub");
        watcher.stop();
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);

        assert_eq!(requested(&board, &pull()).0, 503);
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
    fn a_request_is_refused_while_no_watcher_of_the_hub_has_asked_for_input() {
        let board = Board::serving();
        board.session("hub", &json!({"acceptsDeployRequests": true}));

        assert_eq!(requested(&board, &pull()).0, 503);
    }

    #[test]
    fn a_request_is_refused_by_an_archived_hub() {
        let board = Board::serving();
        let _hub = board.make_hub("hub");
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
        let _hub = board.make_hub("hub");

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
        let _hub = board.make_hub("hub");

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
        let _hub = board.make_hub("hub");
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
        let _hub = board.make_hub("hub");
        requested(&board, &pull());
        board.item("hub", ITEM, &json!({"deployState": "failed"}));

        let (_, reply) = requested(&board, &pull());

        assert_eq!(reply["item"]["deployState"], "requested");
    }

    #[test]
    fn the_status_of_a_requested_deployment_can_be_read() {
        let board = Board::serving();
        let _hub = board.make_hub("hub");
        requested(&board, &pull());

        let (status, reply) = deploy_status(&board, &pull());

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "hub");
        assert_eq!(reply["item"]["deployState"], "requested");
    }

    #[test]
    fn a_hub_keeps_watching_with_no_open_items() {
        let board = Board::serving();
        let mut hub = board.make_hub("hub");

        assert_eq!(
            hub.result(IDLE),
            None,
            "the watcher ended although there was nothing to report"
        );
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

    #[test]
    fn is_taken_over_by_the_listening_hub_once_its_own_has_ended() {
        let board = Board::serving();
        let mut old = board.make_hub("old");
        requested(&board, &pull());
        old.result(REPORT_TIMEOUT)
            .expect("the old hub's watcher reported");
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);
        board.make_ended("old");
        let _new = board.make_hub("new");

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
        board.make_hub_that_was_answered("old");
        requested(&board, &pull());
        board.api(
            "POST",
            "sessions/old/archived",
            Some(&json!({"archived": true})),
        );
        let _new = board.make_hub("new");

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
        let mut old = board.make_hub("old");
        requested(&board, &pull());
        old.result(REPORT_TIMEOUT)
            .expect("the old hub's watcher reported");
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);
        board.api(
            "POST",
            "sessions/old/archived",
            Some(&json!({"archived": true})),
        );
        let _new = board.make_hub("new");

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
        board.make_hub_that_was_answered("old");
        requested(&board, &pull());
        board.show("old");
        board.api(
            "POST",
            "sessions/old/archived",
            Some(&json!({"archived": true})),
        );
        let _new = board.make_hub("new");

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
        let mut old = board.make_hub("old");
        requested(&board, &pull());
        old.result(REPORT_TIMEOUT)
            .expect("the old hub's watcher reported");
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);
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
