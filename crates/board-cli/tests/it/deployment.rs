//! The `deployment` command, end to end: its verbs write and list the rows of a real board server.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::thread;

use crate::common::{Board, Output};
use crate::pty::{HookedSession, Location, hooked_world};
use board_core::config::SESSION_KEY_VARIABLE;
use board_core::deployments::{RowState, RunState};
use serde_json::{Value, json};

const PULL: &str = "https://github.com/example-org/shop/pull/12";
const ROW: &str = "deploy-shop-12";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/901";
const OTHER_RUN: &str = "https://github.com/example-org/shop/actions/runs/902";

fn desk() -> Board {
    let board = Board::serving();
    board.session("s", &json!({"title": "s"}));
    board
}

/// Runs a verb that must succeed in silence.
fn silent(board: &Board, args: &[&str]) {
    assert_eq!(deployment(board, args), Output::of(0, ""), "{args:?}");
}

fn deployment(board: &Board, args: &[&str]) -> Output {
    let mut line = vec!["deployment"];
    line.extend_from_slice(args);
    board.sb(&line)
}

fn refused(sentence: &str) -> Output {
    Output {
        code: Some(1),
        stdout: String::new(),
        stderr: format!("agent-board: {sentence}\n"),
    }
}

fn session(board: &Board) -> Value {
    board.api("GET", "sessions/s", None)
}

#[test]
fn a_session_declares_the_deploy_hub_and_takes_it_back() {
    let board = desk();

    silent(&board, &["hub", "--session", "s"]);
    assert_eq!(session(&board)["declaredViews"], json!(["deployments"]));

    silent(&board, &["hub", "--session", "s", "--none"]);
    assert_eq!(session(&board).get("declaredViews"), None);
}

#[test]
fn a_deployment_is_written_from_the_row_to_success() {
    let board = desk();
    silent(&board, &["hub", "--session", "s"]);

    let added = deployment(&board, &["add", "--session", "s", PULL]);
    assert_eq!(added, Output::of(0, "deploy-shop-12\n"));
    assert_eq!(board.board_item("s", ROW)["deployState"], "queued");
    assert_eq!(board.board_item("s", ROW)["title"], "shop#12");

    silent(
        &board,
        &[
            "state",
            "--session",
            "s",
            ROW,
            "merging",
            "--note",
            "- one check left",
        ],
    );
    silent(&board, &["state", "--session", "s", ROW, "deploying"]);
    assert_eq!(board.board_item("s", ROW)["note"], "- one check left");

    silent(
        &board,
        &[
            "run",
            "--session",
            "s",
            ROW,
            RUN,
            "running",
            "--label",
            "-build",
            "--stage",
            "-1 of 2",
        ],
    );
    silent(
        &board,
        &["run", "--session", "s", ROW, RUN, "waiting_approval"],
    );
    silent(&board, &["run", "--session", "s", ROW, OTHER_RUN, "queued"]);
    let runs = board.board_item("s", ROW)["runs"].clone();
    assert_eq!(runs[0]["label"], "-build");
    assert_eq!(runs[0]["state"], "waiting_approval");
    assert_eq!(runs[0].get("stage"), None);
    assert_eq!(runs[1]["url"], OTHER_RUN);

    silent(
        &board,
        &[
            "note",
            "--session",
            "s",
            ROW,
            "-h is the flag\there\nand more",
        ],
    );
    silent(&board, &["run", "--session", "s", ROW, RUN, "succeeded"]);
    assert_eq!(
        deployment(&board, &["list", "--session", "s"]),
        Output::of(
            0,
            "deploy-shop-12\tdeploying\t1/2\tshop#12\t-h is the flag here and more\n"
        )
    );

    silent(&board, &["note", "--session", "s", ROW, ""]);
    silent(&board, &["state", "--session", "s", ROW, "succeeded"]);
    assert_eq!(board.board_item("s", ROW).get("note"), None);
    assert_eq!(board.board_item("s", ROW)["status"], "done");
}

#[test]
fn a_list_leaves_the_finished_rows_out_unless_all_are_asked_for() {
    let board = desk();
    deployment(
        &board,
        &["add", "--session", "s", PULL, "--title", "-the first"],
    );
    let second = deployment(&board, &["add", "--session", "s", RUN]);
    assert_eq!(second, Output::of(0, "deploy-shop-run-901\n"));
    silent(&board, &["state", "--session", "s", ROW, "succeeded"]);

    let unfinished = "deploy-shop-run-901\tqueued\t0/0\tshop run 901\t\n";
    assert_eq!(
        deployment(&board, &["list", "--session", "s"]),
        Output::of(0, unfinished)
    );
    assert_eq!(
        deployment(&board, &["list", "--session", "s", "--all"]),
        Output::of(
            0,
            &format!("deploy-shop-12\tsucceeded\t0/0\t-the first\t\n{unfinished}")
        )
    );
}

#[test]
fn a_session_without_rows_lists_nothing() {
    let board = desk();

    assert_eq!(
        deployment(&board, &["list", "--session", "s"]),
        Output::of(0, "")
    );
}

#[test]
fn every_state_the_help_lists_is_accepted_and_every_state_is_listed() {
    let board = desk();
    deployment(&board, &["add", "--session", "s", PULL]);
    let help = deployment(&board, &["--help"]).stdout;
    let listed = |heading: &str| -> Vec<String> {
        help.lines()
            .find_map(|line| line.strip_prefix(heading))
            .expect("the line of the states")
            .trim()
            .split(", ")
            .map(str::to_owned)
            .collect()
    };

    let row_states = listed("States:");
    let run_states = listed("Run states:");

    assert!(
        row_states
            .iter()
            .eq(RowState::ALL.iter().map(|state| state.as_str()))
    );
    assert!(
        run_states
            .iter()
            .eq(RunState::ALL.iter().map(|state| state.as_str()))
    );
    for state in &row_states {
        silent(&board, &["state", "--session", "s", ROW, state]);
    }
    for state in &run_states {
        silent(&board, &["run", "--session", "s", ROW, RUN, state]);
    }
}

#[test]
fn what_the_server_refuses_is_said_and_fails() {
    let board = desk();
    deployment(&board, &["add", "--session", "s", PULL]);

    for (args, sentence) in [
        (
            &[
                "add",
                "--session",
                "s",
                "https://github.com/example-org/shop/issues/1",
            ][..],
            "expected the URL of a GitHub pull request \
             (https://github.com/<owner>/<repo>/pull/<number>) or of a workflow run \
             (https://github.com/<owner>/<repo>/actions/runs/<run id>)",
        ),
        (
            &[
                "add",
                "--session",
                "s",
                "https://github.com/another-org/shop/pull/12",
            ],
            "deploy-shop-12 is already used for another address on this board",
        ),
        (
            &["state", "--session", "s", "deploy-shop-13", "queued"],
            "no deployment deploy-shop-13 on this board",
        ),
        (
            &["run", "--session", "s", ROW, PULL, "queued"],
            "expected the URL of a workflow run \
             (https://github.com/<owner>/<repo>/actions/runs/<run id>)",
        ),
        (
            &["note", "--session", "s", "deploy-shop-13", "text"],
            "no deployment deploy-shop-13 on this board",
        ),
    ] {
        assert_eq!(deployment(&board, args), refused(sentence), "{args:?}");
    }
    for args in [
        &["hub", "--session", "nobody"][..],
        &["list", "--session", "nobody"],
        &["add", "--session", "nobody", PULL],
    ] {
        let output = deployment(&board, args);
        assert_eq!(output.code, Some(1), "{args:?}");
        assert_eq!(output.stdout, "", "{args:?}");
        assert!(
            output.stderr.contains("nobody"),
            "{args:?}: {}",
            output.stderr
        );
    }
}

/// Answers like a board server that has no route of the deployments.
fn older_server(listener: TcpListener) {
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("a connection");
            let mut reader = BufReader::new(stream.try_clone().expect("a second handle"));
            let mut request = String::new();
            reader.read_line(&mut request).expect("a request line");
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("a header");
                let Some((name, value)) = line.trim_end().split_once(':') else {
                    break;
                };
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().expect("a length");
                }
            }
            std::io::copy(
                &mut std::io::Read::take(reader, length),
                &mut std::io::sink(),
            )
            .expect("the body");
            let (status, body) = if request.contains(" /health ") {
                (200, r#"{"service": "session-board"}"#)
            } else {
                (404, r#"{"error": "nothing at /api"}"#)
            };
            write!(
                stream,
                "HTTP/1.1 {status} Reason\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("a reply");
        }
    });
}

#[test]
fn an_older_server_is_named_by_every_verb() {
    let mut board = Board::without_service();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    board.port = listener.local_addr().expect("an address").port();
    older_server(listener);

    for args in [
        &["hub", "--session", "s"][..],
        &["add", "--session", "s", PULL],
        &["state", "--session", "s", ROW, "queued"],
        &["run", "--session", "s", ROW, RUN, "queued"],
        &["note", "--session", "s", ROW, "text"],
        &["list", "--session", "s"],
        &["find", "--session", "s", PULL],
    ] {
        assert_eq!(
            deployment(&board, args),
            refused("the board server is older than this command and has to be restarted"),
            "{args:?}"
        );
    }
}

const UNDRIVEN_PULL: &str = "https://github.com/example-org/shop/pull/13";

/// A run of `find` that did not get an answer: nothing on standard output.
fn unanswered(code: i32, sentence: &str) -> Output {
    Output {
        code: Some(code),
        stdout: String::new(),
        stderr: format!("agent-board: {sentence}\n"),
    }
}

/// `deployment find` for the tab `sid`, as a program whose session key is `key` runs it. No
/// assertion message may hold the key.
fn find_with_key(board: &Board, key: &str, sid: &str, urls: &[&str]) -> Output {
    let mut line = vec!["deployment", "find", "--session", sid];
    line.extend_from_slice(urls);
    board.sb_with(&line, "", &[(SESSION_KEY_VARIABLE, key)])
}

#[test]
fn find_prints_the_rows_to_the_session_of_the_tab_and_refuses_another_tab_and_a_dead_key() {
    let world = hooked_world();
    let board = &world.board;
    board.session("hub", &json!({"title": "secret title"}));
    silent(board, &["hub", "--session", "hub"]);
    let added = deployment(board, &["add", "--session", "hub", PULL]);
    assert_eq!(added.code, Some(0));
    board.make_live("hub");
    let own = HookedSession::launch(&world, "own", Location::Host);
    own.start();
    let (sid, key) = (own.sid.clone(), own.variable(SESSION_KEY_VARIABLE));

    let found = find_with_key(board, &key, &sid, &[PULL, UNDRIVEN_PULL]);

    assert_eq!((found.code, found.stderr.as_str()), (Some(0), ""));
    assert_eq!(
        serde_json::from_str::<Value>(&found.stdout).expect("JSON"),
        json!({"pulls": [
            {"pull": PULL, "row": {
                "url": PULL,
                "deployState": "queued",
                "title": "shop#12",
                "runs": [],
                "hubLive": true,
            }},
            {"pull": UNDRIVEN_PULL, "row": null},
        ]})
    );
    assert_eq!(
        find_with_key(board, &key, &sid, &["shop#12"]),
        unanswered(1, "not the URL of a GitHub pull request: shop#12")
    );
    assert_eq!(
        find_with_key(board, &key, "hub", &[PULL]),
        unanswered(3, "this is for the session of this tab alone")
    );

    own.quit();

    assert_eq!(
        find_with_key(board, &key, &sid, &[PULL]),
        unanswered(3, "this session key is of no session that runs")
    );
}

#[test]
fn find_without_a_session_key_is_a_refusal_and_not_an_empty_answer() {
    let board = desk();

    assert_eq!(
        deployment(&board, &["find", "--session", "s", PULL]),
        unanswered(3, "this needs the session key of a session")
    );
}

#[test]
fn find_says_apart_that_no_server_answers_and_starts_none() {
    let board = Board::without_service();

    assert_eq!(
        deployment(&board, &["find", "--session", "s", PULL]),
        unanswered(4, "the board server did not answer (curl exit 7)")
    );
}

#[test]
fn find_is_not_for_a_paired_device() {
    let board = desk();
    let paired = board.sb(&["pair"]);
    let code = paired
        .stdout
        .strip_prefix("pairing code: ")
        .and_then(|text| text.split_once('\n'))
        .expect("a line with the code")
        .0;
    let (status, reply) = board
        .http(
            "POST",
            "/api/pairing-codes/redeem",
            Some(&json!({"code": code})),
        )
        .expect("the board answers");
    assert_eq!(status, 200);
    let bearer = format!("Bearer {}", reply["token"].as_str().expect("a token"));

    let answer = board.http_raw(
        "GET",
        "/api/sessions/s/pull-deployments?pulls=shop",
        &[("Authorization", &bearer)],
        "",
    );

    assert_eq!(
        answer,
        Some((403, json!({"error": "this is not for a paired device"})))
    );
}
