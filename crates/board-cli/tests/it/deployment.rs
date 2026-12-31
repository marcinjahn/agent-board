//! The `deployment` command, end to end: its verbs write and list the entries of a real board
//! server's deploy queue.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::thread;

use crate::common::{AT_ONCE, Board, Output, entry_id, pull_url, wait_until};
use crate::pty::{HookedSession, Location, hooked_world};
use board_core::config::SESSION_KEY_VARIABLE;
use board_core::deployments::{RowState, RunState};
use serde_json::{Value, json};

const PULL: &str = "https://github.com/example-org/shop/pull/12";
const ROW: &str = "deploy-example-org-shop-12";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/901";
const OTHER_RUN: &str = "https://github.com/example-org/shop/actions/runs/902";

/// A board whose accepted deploy hub is the session `s`.
fn desk() -> Board {
    let board = Board::serving();
    board.make_hub("s");
    board
}

/// Runs a verb inside the session `s` that must succeed in silence.
fn silent(board: &Board, args: &[&str]) {
    assert_eq!(deployment(board, args), Output::of(0, ""), "{args:?}");
}

/// Runs a verb inside the session `s`.
fn deployment(board: &Board, args: &[&str]) -> Output {
    board.sb_as("s", &[&["deployment"], args].concat())
}

/// Runs a verb in a program that has no session key.
fn without_key(board: &Board, args: &[&str]) -> Output {
    board.sb(&[&["deployment"], args].concat())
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
    let board = Board::serving();
    board.run_session("s");

    silent(&board, &["hub", "--session", "s"]);
    assert_eq!(session(&board)["declaredViews"], json!(["deployments"]));

    silent(&board, &["hub", "--session", "s", "--none"]);
    assert_eq!(session(&board).get("declaredViews"), None);
}

#[test]
fn a_hub_works_on_the_queue_once_the_owner_accepted_it() {
    let board = Board::serving();
    board.run_session("s");
    silent(&board, &["hub", "--session", "s", "--notes"]);

    assert_eq!(
        deployment(&board, &["add", "--session", "s", PULL]),
        refused(
            "only the accepted deploy hub can do this; a session that said it is the hub waits \
             until the owner presses \"Accept\" on the Deploys place of the board"
        )
    );
    board.accept_hub("s");

    assert_eq!(
        deployment(&board, &["add", "--session", "s", PULL]),
        Output::of(0, &format!("{ROW}\n"))
    );
}

#[test]
fn a_hub_without_a_session_key_is_refused() {
    let board = Board::serving();
    board.session("s", &json!({"title": "s"}));

    assert_eq!(
        without_key(&board, &["hub", "--session", "s"]),
        refused("This hub has no key of its own; start a fresh one")
    );
    assert_eq!(session(&board).get("declaredViews"), None);
}

#[test]
fn a_session_says_what_it_waits_for_and_takes_it_back_in_silence() {
    let board = Board::serving();
    board.run_session("s");

    let waits = || {
        let text = fs::read_to_string(board.state().join("boards/s.json")).expect("the board");
        serde_json::from_str::<Value>(&text).expect("JSON")["deploymentWaits"].clone()
    };

    silent(&board, &["wait", "--session", "s", PULL, "deployed"]);
    assert_eq!(waits()[0]["for"], "deployed");

    silent(&board, &["wait", "--session", "s", PULL, "--none"]);
    assert_eq!(waits(), Value::Null);
}

#[test]
fn a_wait_of_a_session_the_board_cannot_type_into_is_said_to_be_the_sessions_to_watch() {
    let mut board = Board::without_service();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    board.port = listener.local_addr().expect("an address").port();
    older_server(listener, (200, r#"{"waiting": true, "typed": false}"#));

    assert_eq!(
        without_key(&board, &["wait", "--session", "s", PULL, "merged"]),
        Output {
            code: Some(0),
            stdout: String::new(),
            stderr: "deployment wait: the board cannot type into this session, so watch the pull \
                     request yourself\n"
                .to_owned(),
        }
    );
}

#[test]
fn a_deployment_under_way_is_not_added_again_and_that_is_said() {
    let board = desk();
    deployment(&board, &["add", "--session", "s", PULL]);

    let again = deployment(&board, &["add", "--session", "s", PULL]);

    assert_eq!(
        again,
        Output {
            code: Some(0),
            stdout: format!("{ROW}\n"),
            stderr: format!(
                "deployment add: {ROW} is under way already, in the state queued; nothing was \
                 changed\n"
            ),
        }
    );
}

#[test]
fn a_hub_reads_the_deploy_note_and_the_signals_of_the_owner() {
    let board = Board::serving();
    board.make_hub_that_reads_notes("s");
    let url = pull_url("shop", 12);
    let entry = &entry_id(&url);
    board.api(
        "POST",
        "deploy-requests",
        Some(&json!({"url": url, "note": "after the backup\nand slowly"})),
    );

    assert!(wait_until(AT_ONCE, || board.typed_into("s").len() == 1));
    let typed = board.typed_into("s").remove(0);
    let line = format!("Board: deploy requested, with a note: {url} (deployment {entry})");
    assert!(typed.starts_with(&line), "{typed}");
    assert!(!typed.contains("backup"), "{typed}");

    let shown = || deployment(&board, &["show", "--session", "s", entry]).stdout;
    let before = shown();
    assert!(
        before.contains("deploy note, the owner's words, "),
        "{before}"
    );
    assert!(
        before.contains("\n> after the backup\n> and slowly\n"),
        "{before}"
    );
    assert!(
        before.ends_with("\nsignals of the owner: none\n"),
        "{before}"
    );

    let gate = "the production gate";
    silent(&board, &["hold", "--session", "s", entry, "--before", gate]);
    assert!(shown().contains(&format!("\nheld before: {gate}, since ")));
    board.api("POST", &format!("deploys/{entry}/go-on"), None);

    let after = shown();
    assert!(!after.contains("\nheld before: "), "{after}");
    assert!(
        after.ends_with(&format!(": go on, held before {gate}\n")),
        "{after}"
    );
}

#[test]
fn a_deployment_that_asks_the_user_names_the_item_of_the_question() {
    let board = desk();
    board.item("s", "ask", &json!({"kind": "decision", "title": "Which?"}));
    deployment(&board, &["add", "--session", "s", PULL]);

    silent(
        &board,
        &[
            "state",
            "--session",
            "s",
            ROW,
            "needs_you",
            "--question",
            "ask",
        ],
    );
    let question = || board.api("GET", "deploys", None)["entries"][0]["question"].clone();
    assert_eq!(question(), json!({"sid": "s", "item": "ask"}));

    assert_eq!(
        deployment(
            &board,
            &[
                "state",
                "--session",
                "s",
                ROW,
                "queued",
                "--question",
                "ask",
            ]
        ),
        refused("a question goes with the state needs_you alone")
    );
    assert_eq!(question(), json!({"sid": "s", "item": "ask"}));
}

#[test]
fn a_session_offers_its_pull_request_and_takes_the_offer_back() {
    let board = Board::serving();
    board.session("s", &json!({"title": "s"}));
    let url = pull_url("shop", 12);
    board.item(
        "s",
        "cart",
        &json!({"kind": "pr", "title": "Add a cart", "url": url}),
    );
    board.item("s", "ask", &json!({"kind": "decision", "title": "Which?"}));
    let offers = || board.api("GET", "deploys", None)["offers"].clone();

    board.sb_ok(&["item", "--session", "s", "cart", "--deploy-ready"]);
    assert_eq!(offers()[0]["item"], "cart");
    assert_eq!(offers()[0]["url"], url);

    board.sb_ok(&["item", "--session", "s", "cart", "--no-deploy-ready"]);
    assert_eq!(offers(), json!([]));

    let output = board.sb(&["item", "--session", "s", "ask", "--deploy-ready"]);
    assert_eq!(output.code, Some(1));
    assert!(
        output.stderr.contains("no open pull request"),
        "{}",
        output.stderr
    );
    assert_eq!(offers(), json!([]));
}

#[test]
fn a_deployment_is_written_from_the_row_to_success() {
    let board = desk();

    let added = deployment(&board, &["add", "--session", "s", PULL]);
    assert_eq!(added, Output::of(0, "deploy-example-org-shop-12\n"));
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
            "deploy-example-org-shop-12\tdeploying\t1/2\tshop#12\t-h is the flag here and more\n"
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
    assert_eq!(second, Output::of(0, "deploy-example-org-shop-run-901\n"));
    silent(&board, &["state", "--session", "s", ROW, "succeeded"]);

    let unfinished = "deploy-example-org-shop-run-901\tqueued\t0/0\tshop run 901\t\n";
    assert_eq!(
        deployment(&board, &["list", "--session", "s"]),
        Output::of(0, unfinished)
    );
    assert_eq!(
        deployment(&board, &["list", "--session", "s", "--all"]),
        Output::of(
            0,
            &format!("{ROW}\tsucceeded\t0/0\t-the first\t\n{unfinished}")
        )
    );
}

#[test]
fn an_empty_queue_lists_nothing() {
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
            &["state", "--session", "s", "deploy-shop-13", "queued"],
            "no deployment deploy-shop-13 on this board",
        ),
        (
            &["show", "--session", "s", "deploy-shop-13"],
            "no deployment deploy-shop-13 on this board",
        ),
        (
            &["hold", "--session", "s", ROW, "--before", " "],
            "say in short words what the deployment is held before",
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
        assert_eq!(
            deployment(&board, args),
            refused("this is for the session of this tab alone"),
            "{args:?}"
        );
    }
}

#[test]
fn repositories_of_one_name_have_deployments_of_their_own() {
    let board = desk();
    deployment(&board, &["add", "--session", "s", PULL]);

    let other = "https://github.com/another-org/shop/pull/12";
    assert_eq!(
        deployment(&board, &["add", "--session", "s", other]),
        Output::of(0, "deploy-another-org-shop-12\n")
    );
}

/// Answers like a board server that has no route of the deployments.
const NO_ROUTE: (u16, &str) = (404, r#"{"error": "nothing at /api"}"#);

/// Answers like a board server: its health as one does, and every other request with `answer`.
fn older_server(listener: TcpListener, answer: (u16, &'static str)) {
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
                answer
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
    older_server(listener, NO_ROUTE);

    for args in [
        &["hub", "--session", "s"][..],
        &["add", "--session", "s", PULL],
        &["show", "--session", "s", ROW],
        &["state", "--session", "s", ROW, "queued"],
        &["hold", "--session", "s", ROW, "--before", "production"],
        &["run", "--session", "s", ROW, RUN, "queued"],
        &["note", "--session", "s", ROW, "text"],
        &["list", "--session", "s"],
        &["find", "--session", "s", PULL],
        &["wait", "--session", "s", PULL, "merged"],
    ] {
        assert_eq!(
            without_key(&board, args),
            refused("the board server is older than this command and has to be restarted"),
            "{args:?}"
        );
    }
}

/// A server that has the route and passes over what it does not know says nothing of the lines.
#[test]
fn asking_for_lines_fails_when_the_server_does_not_say_it_took_them() {
    let mut board = Board::without_service();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    board.port = listener.local_addr().expect("an address").port();
    older_server(listener, (200, "{}"));

    assert_eq!(
        without_key(&board, &["hub", "--session", "s", "--lines"]),
        refused("the board server is older than this command and has to be restarted")
    );
    assert_eq!(
        without_key(&board, &["hub", "--session", "s"]),
        Output::of(0, "")
    );
}

#[test]
fn a_hub_that_asks_for_lines_is_told_of_by_the_queue() {
    let board = Board::serving();
    board.run_session("s");

    silent(&board, &["hub", "--session", "s", "--lines"]);
    board.api("POST", "deploys/hub/accept", Some(&json!({"sid": "s"})));

    assert_eq!(board.api("GET", "deploys", None)["hub"]["lines"], true);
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
    board.make_hub("hub");
    board.session("hub", &json!({"title": "secret title"}));
    board.sb_ok_as("hub", &["deployment", "add", "--session", "hub", PULL]);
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
        without_key(&board, &["find", "--session", "s", PULL]),
        unanswered(3, "this needs the session key of a session")
    );
}

#[test]
fn find_says_apart_that_no_server_answers_and_starts_none() {
    let board = Board::without_service();

    assert_eq!(
        without_key(&board, &["find", "--session", "s", PULL]),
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
