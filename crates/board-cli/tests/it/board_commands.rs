//! The commands that work on a board, run as the binary against a board server of their own.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write as _};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::ffi::OsStrExt;
use std::process::{Child, Command, Stdio};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use crate::common::{Board, Output};
use board_core::lifeline::is_live;
use board_core::store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;

/// The exit status and the output of a run, with what differs from run to run replaced.
fn report(board: &Board, output: &Output) -> String {
    let code = output
        .code
        .map_or("none".to_owned(), |code| code.to_string());
    let text = format!(
        "exit: {code}\n--- stdout ---\n{}--- stderr ---\n{}",
        output.stdout, output.stderr
    );
    board.redact(&redact_times(&text))
}

/// Replaces every `YYYY-MM-DDTHH:MM:SSZ` with `[time]`.
fn redact_times(text: &str) -> String {
    const SHAPE: &[u8; 20] = b"dddd-dd-ddTdd:dd:ddZ";
    let is_time = |bytes: &[u8]| {
        bytes.len() == SHAPE.len()
            && bytes.iter().zip(SHAPE).all(|(byte, shape)| match shape {
                b'd' => byte.is_ascii_digit(),
                _ => byte == shape,
            })
    };
    let bytes = text.as_bytes();
    let mut redacted = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if is_time(bytes.get(at..at + SHAPE.len()).unwrap_or_default()) {
            redacted.extend_from_slice(b"[time]");
            at += SHAPE.len();
        } else {
            redacted.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(redacted).expect("only ASCII was replaced")
}

fn ok(output: &Output) {
    assert!(output.success(), "{output:?}");
}

/// A board with session `s1`, an action `rotate-key` and a decision `pick-ttl`.
fn board_with_items() -> Board {
    let board = Board::new();
    board.session("s1", &json!({}));
    ok(&board.sb(&[
        "item",
        "--session",
        "s1",
        "rotate-key",
        r#"{"kind": "action", "title": "Rotate the key"}"#,
    ]));
    ok(&board.sb(&[
        "item",
        "--session",
        "s1",
        "pick-ttl",
        r#"{"kind": "decision", "title": "Pick a TTL"}"#,
    ]));
    board
}

#[test]
fn a_session_and_its_items_are_shown_as_pretty_json() {
    let board = Board::new();

    board.session("s1", &json!({}));

    let item = board.sb(&[
        "item",
        "--session",
        "s1",
        "pick-ttl",
        r#"{"kind": "decision", "title": "Pick a TTL", "options": [{"label": "5m"}]}"#,
    ]);
    let shown = board.sb(&["show", "--session", "s1"]);

    ok(&item);
    assert_eq!((item.stdout.as_str(), item.stderr.as_str()), ("", ""));
    insta::assert_snapshot!(report(&board, &shown));
}

#[test]
fn fields_are_read_from_stdin_when_there_is_no_argument() {
    let board = Board::new();

    board.session("s1", &json!({}));

    let item = board.sb_with(
        &["item", "--session", "s1", "a"],
        "\n{\"kind\": \"action\",\n \"title\": \"A\"}\n",
        &[],
    );
    let shown = board.sb(&["show", "--session", "s1"]);

    ok(&item);
    insta::assert_snapshot!(report(&board, &shown));
}

#[test]
fn fields_that_are_not_a_json_object_are_refused() {
    let board = Board::new();
    let mut runs = String::new();

    for (args, stdin) in [
        (&["item", "--session", "s1", "a", "[1]"][..], ""),
        (&["item", "--session", "s1", "a", "nope"], ""),
        (&["item", "--session", "s1", "a", "\"text\""], ""),
        (&["item", "--session", "s1", "a"], "7"),
        (&["item", "--session", "s1", "a"], ""),
        (&["item", "--session", "s1", "a"], "{} {}"),
    ] {
        let output = board.sb_with(args, stdin, &[]);
        let _ = write!(runs, "{args:?} < {stdin:?}\n{}\n", report(&board, &output));
    }

    insta::assert_snapshot!(runs);
    assert!(
        !board.answers(),
        "no server was started for a refused argument"
    );
}

#[test]
fn an_item_on_a_session_without_a_board_is_refused() {
    let board = Board::new();

    let output = board.sb(&["item", "--session", "missing", "a", r#"{"title": "A"}"#]);

    insta::assert_snapshot!(report(&board, &output));
}

#[test]
fn options_the_page_cannot_draw_are_refused() {
    let board = board_with_items();

    let output = board.sb(&[
        "item",
        "--session",
        "s1",
        "pick-ttl",
        r#"{"options": ["A", "B"]}"#,
    ]);

    insta::assert_snapshot!(report(&board, &output));
}

#[test]
fn command_blocks_read_from_stdin_are_shown_as_written() {
    let board = Board::new();
    board.session("s1", &json!({}));

    let item = board.sb_with(
        &["item", "--session", "s1", "a"],
        r#"{"kind": "action", "commands": [
            {"label": "On the host", "text": "cd ~/code\n\tjj git fetch\n"},
            {"text": "echo 'zażółć'"}
        ]}"#,
        &[],
    );
    let shown = board.sb(&["show", "--session", "s1"]);

    ok(&item);
    insta::assert_snapshot!(report(&board, &shown));
}

#[test]
fn command_blocks_that_break_the_rule_are_refused() {
    let board = board_with_items();

    let output = board.sb(&[
        "item",
        "--session",
        "s1",
        "rotate-key",
        r#"{"commands": [{"text": "ls\u00a0-l"}]}"#,
    ]);

    insta::assert_snapshot!(report(&board, &output));
}

#[test]
fn an_item_takes_every_field_that_its_help_names() {
    let board = board_with_items();
    let fields = json!({
        "kind": "pr",
        "title": "Merge shop#412",
        "why": "Approved and green.",
        "unblocks": "The release",
        "order": 2,
        "status": "done",
        "url": "https://github.com/example-org/shop/pull/412",
        "linkLabel": "The pull request",
        "options": [{"label": "Keep", "detail": "As it is"}, {"label": "Drop"}],
        "recommended": "Keep",
        "commands": [{"text": "make", "label": "On the host"}],
        "note": "After the release",
        "repo": "example-org/shop",
        "number": 412,
        "body": "The release is **ready**.",
        "tone": "warning",
    });

    let help = board.sb_ok(&["item", "--help"]);
    board.item("s1", "merge-shop-412", &fields);
    let item = board.board_item("s1", "merge-shop-412");

    let (_, named) = help.split_once("\nFields:\n").expect("the fields");
    let (named, _) = named.split_once("\n\n").expect("the end of the fields");
    let mut named: Vec<&str> = named
        .lines()
        .filter(|line| !line.starts_with("   "))
        .filter_map(|line| line.split_whitespace().next())
        .chain(["kind"])
        .collect();
    let written = fields.as_object().expect("an object");
    let mut written_keys: Vec<&str> = written.keys().map(String::as_str).collect();
    named.sort_unstable();
    written_keys.sort_unstable();
    assert_eq!(named, written_keys);
    for (key, value) in written {
        assert_eq!(&item[key], value, "{key}");
    }
}

#[test]
fn the_phase_option_sets_the_phase_of_the_item() {
    let board = board_with_items();

    let output = board.sb(&[
        "item",
        "--session",
        "s1",
        "rotate-key",
        "{}",
        "--phase",
        "63",
    ]);

    ok(&output);
    let item = board.board_item("s1", "rotate-key");
    assert_eq!(item["phase"], "63");
    assert_eq!(item["title"], "Rotate the key");
}

#[test]
fn a_phase_given_twice_is_refused_and_nothing_is_sent() {
    let board = board_with_items();
    let before = board.show("s1");

    let output = board.sb(&[
        "item",
        "--session",
        "s1",
        "rotate-key",
        r#"{"title": "After", "phase": "7"}"#,
        "--phase",
        "63",
    ]);

    assert_eq!(output.code, Some(1), "{output:?}");
    assert!(
        output
            .stderr
            .contains(r#"give the phase once, with --phase or as "phase" in the JSON"#),
        "{output:?}"
    );
    assert_eq!(board.show("s1"), before);
}

#[test]
fn the_task_option_sets_the_task_beside_the_phase() {
    let board = board_with_items();

    let output = board.sb(&[
        "item",
        "--session",
        "s1",
        "rotate-key",
        "{}",
        "--phase",
        "63",
        "--task",
        "13",
    ]);

    ok(&output);
    let item = board.board_item("s1", "rotate-key");
    assert_eq!(item["phase"], "63");
    assert_eq!(item["task"], "13");
}

#[test]
fn a_task_given_twice_is_refused_and_nothing_is_sent() {
    let board = board_with_items();
    let before = board.show("s1");

    let output = board.sb(&[
        "item",
        "--session",
        "s1",
        "rotate-key",
        r#"{"title": "After", "task": "7"}"#,
        "--phase",
        "63",
        "--task",
        "13",
    ]);

    assert_eq!(output.code, Some(1), "{output:?}");
    assert!(
        output
            .stderr
            .contains(r#"give the task once, with --task or as "task" in the JSON"#),
        "{output:?}"
    );
    assert_eq!(board.show("s1"), before);
}

#[test]
fn a_task_without_the_phase_option_is_refused_and_nothing_is_sent() {
    let board = board_with_items();
    let before = board.show("s1");

    for fields in [
        r#"{"title": "After"}"#,
        r#"{"title": "After", "phase": "63"}"#,
    ] {
        let output = board.sb(&[
            "item",
            "--session",
            "s1",
            "rotate-key",
            fields,
            "--task",
            "13",
        ]);

        assert_eq!(output.code, Some(1), "{output:?}");
        assert!(
            output
                .stderr
                .contains("--task goes with --phase, which names the phase the task is of"),
            "{output:?}"
        );
        assert_eq!(board.show("s1"), before);
    }
}

#[test]
fn asking_for_the_help_of_a_command_writes_nothing() {
    let board = board_with_items();
    let before = (board.show("s1"), board.page_session("s1"));

    for line in [
        &["item", "--help"][..],
        &["item", "rotate-key", "--help"],
        &["item", "--session", "s1", "--help"],
        &["show", "--help"],
        &["done", "--help"],
        &["done", "rotate-key", "--help"],
        &["done", "--session", "s1", "rotate-key", "-h"],
        &["finished", "--help"],
        &["finished", "--session", "s1", "--help"],
        &["finished", "-h"],
    ] {
        let output = board.sb_with(line, "", &[("CLAUDE_CODE_SESSION_ID", "s1")]);

        ok(&output);
        assert!(
            output.stdout.contains("Usage: agent-board "),
            "{line:?}: {}",
            output.stdout
        );
        assert_eq!(
            (board.show("s1"), board.page_session("s1")),
            before,
            "{line:?}"
        );
    }
}

#[test]
fn done_hands_an_action_back_for_its_session_to_close() {
    let board = board_with_items();

    let output = board.sb(&["done", "--session", "s1", "rotate-key", "rotated"]);
    let shown = board.sb(&["show", "--session", "s1"]);

    insta::assert_snapshot!(report(&board, &output));
    let shown: Value = serde_json::from_str(&shown.stdout).expect("a board");
    let item = &shown["items"][0];
    assert_eq!(item["id"], "rotate-key");
    assert_eq!(item["status"], "open");
    assert_eq!(item["pending"], true);
}

#[test]
fn done_without_a_note_hands_it_back_all_the_same() {
    let board = board_with_items();

    let output = board.sb(&["done", "--session", "s1", "rotate-key"]);

    insta::assert_snapshot!(report(&board, &output));
}

#[test]
fn done_relays_what_the_server_refuses() {
    let board = board_with_items();
    let mut runs = String::new();

    for args in [
        &["done", "--session", "s1", "pick-ttl"][..],
        &["done", "--session", "s1", "nope"],
        &["done", "--session", "missing", "rotate-key"],
    ] {
        let output = board.sb(args);
        let _ = write!(runs, "{args:?}\n{}\n", report(&board, &output));
    }

    insta::assert_snapshot!(runs);
}

#[test]
fn a_command_without_what_it_needs_prints_its_usage() {
    let board = Board::new();
    let mut runs = String::new();

    for args in [
        &["item", "--session", "s1"][..],
        &["item", "--session", "s1", "bad id", "{}"],
        &["done", "--session", "s1"],
        &["done", "--session", "s1", ".a"],
    ] {
        let output = board.sb(args);
        let _ = write!(runs, "{args:?}\n{}\n", report(&board, &output));
    }

    insta::assert_snapshot!(runs);
    assert!(!board.answers(), "no server was started for a usage error");
}

// ---- the initiative of a session -------------------------------------------------------

/// An initiative directory of one phase, made for the test.
fn initiative_directory() -> TempDir {
    let directory = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a directory");
    fs::write(
        directory.path().join("PHASES.json"),
        r#"{"initiative": "made-up", "phases": [{"id": 1, "title": "Only"}]}"#,
    )
    .expect("the phases are written");
    directory
}

fn path_of(directory: &TempDir) -> &str {
    directory.path().to_str().expect("a UTF-8 path")
}

/// The slug of the initiative that session `sid` shows.
fn shown_initiative(board: &Board, sid: &str) -> Option<String> {
    board.show(sid)["initiative"]["slug"]
        .as_str()
        .map(str::to_owned)
}

#[test]
fn an_initiative_is_named_and_taken_back_in_silence() {
    let board = Board::new();
    let directory = initiative_directory();
    board.session("s1", &json!({}));

    let named = board.sb(&["initiative", "--session", "s1", path_of(&directory)]);
    let while_named = shown_initiative(&board, "s1");
    let taken_back = board.sb(&["initiative", "--session", "s1", "--none"]);

    assert_eq!(named, Output::of(0, ""));
    assert_eq!(while_named.as_deref(), Some("made-up"));
    assert_eq!(taken_back, Output::of(0, ""));
    assert_eq!(shown_initiative(&board, "s1"), None);
}

#[test]
fn an_initiative_is_named_from_a_cage_in_the_same_way() {
    let board = Board::serving();
    let directory = initiative_directory();
    board.session("s1", &json!({}));
    let cage = [("AGENT_CAGE", "1")];

    let named = board.sb_with(
        &["initiative", "--session", "s1", path_of(&directory)],
        "",
        &cage,
    );
    let while_named = shown_initiative(&board, "s1");
    let refused = board.sb_with(&["initiative", "--session", "s1", "plan"], "", &cage);
    let taken_back = board.sb_with(&["initiative", "--session", "s1", "--none"], "", &cage);

    assert_eq!(named, Output::of(0, ""));
    assert_eq!(while_named.as_deref(), Some("made-up"));
    assert_eq!(refused.code, Some(1));
    assert_eq!(taken_back, Output::of(0, ""));
    assert_eq!(shown_initiative(&board, "s1"), None);
}

#[test]
fn a_session_without_a_board_is_told_how_one_is_started_by_every_command_that_needs_one() {
    let board = Board::new();

    for args in [
        &["item", "--session", "unknown", "i", "{}"][..],
        &["initiative", "--session", "unknown", "--none"],
        &["finished", "--session", "unknown", "done"],
        &["deployment", "hub", "--session", "unknown"],
    ] {
        let output = board.sb(args);

        assert_eq!(output.code, Some(1), "{args:?}: {output:?}");
        assert!(
            output.stderr.contains(
                "session unknown has no board; a session gets one when it is started with \
                 `agent-board launch`"
            ),
            "{args:?}: {output:?}"
        );
    }
    assert!(!board.board_file("unknown").exists());
}

#[test]
fn initiative_relays_what_the_server_refuses() {
    let board = Board::new();
    let directory = initiative_directory();
    let missing = directory.path().join("missing");
    let missing = missing.to_str().expect("a UTF-8 path");
    board.session("s1", &json!({}));
    ok(&board.sb(&["initiative", "--session", "s1", path_of(&directory)]));

    for (args, reason) in [
        (
            ["initiative", "--session", "s1", "plan"],
            "the initiative directory must be given as an absolute path",
        ),
        (
            ["initiative", "--session", "s1", missing],
            "the initiative directory does not exist",
        ),
        (
            ["initiative", "--session", "unknown", path_of(&directory)],
            "session unknown has no board; a session gets one when it is started with \
             `agent-board launch`",
        ),
        (
            ["initiative", "--session", "unknown", "--none"],
            "session unknown has no board; a session gets one when it is started with \
             `agent-board launch`",
        ),
    ] {
        let output = board.sb(&args);

        assert_eq!(output.code, Some(1), "{args:?}");
        assert_eq!(output.stdout, "", "{args:?}");
        assert_eq!(
            output.stderr,
            format!("agent-board: {reason}\n"),
            "{args:?}"
        );
    }
    assert_eq!(shown_initiative(&board, "s1").as_deref(), Some("made-up"));
}

#[test]
fn initiative_prints_its_usage_for_a_command_line_it_cannot_take() {
    let board = Board::new();

    for args in [
        &["initiative", "--session", "s1"][..],
        &["initiative", "--session", "s1", ""],
        &["initiative", "--session", "s1", "/plan", "--none"],
        &["initiative", "--session", "s1", "--none", "/plan"],
        &["initiative", "--session", "s1", "--none", "--none"],
        &["initiative", "--session", "s1", "/plan", "/other"],
        &["initiative", "--session", "s1", "/plan", ""],
    ] {
        let output = board.sb(args);

        assert_eq!(output.code, Some(1), "{args:?}");
        assert_eq!(output.stdout, "", "{args:?}");
        assert_eq!(
            output.stderr,
            "agent-board: usage: agent-board initiative <absolute directory> | --none \
             [--session <SID>]\n",
            "{args:?}"
        );
    }
    assert!(!board.answers(), "no server was started for a usage error");
}

#[test]
fn a_directory_that_is_not_utf_8_is_a_usage_error() {
    let board = Board::new();

    let output = board
        .command(&["initiative", "--session", "s1"])
        .arg(OsStr::from_bytes(b"/plan\xff"))
        .output()
        .expect("the binary runs");

    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .starts_with("agent-board: usage: agent-board initiative ")
    );
    assert!(!board.answers(), "no server was started for a usage error");
}

/// Answers the health check and then one request as a board server that has no route for it.
fn serve_as_an_older_server(listener: &TcpListener) {
    for _ in 0..2 {
        let (stream, _) = listener.accept().expect("a connection");
        let mut reader = BufReader::new(stream);
        let mut request = String::new();
        reader.read_line(&mut request).expect("a request line");
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).expect("a header");
            if header.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().expect("a length");
            }
        }
        reader
            .read_exact(&mut vec![0; length])
            .expect("the request body");
        let (status, body) = if request.starts_with("GET /health ") {
            ("200 OK", r#"{"service": "session-board"}"#)
        } else {
            (
                "404 Not Found",
                r#"{"error": "nothing at POST /api/sessions/s1/initiative"}"#,
            )
        };
        write!(
            reader.into_inner(),
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("the reply is written");
    }
}

#[test]
fn a_server_without_the_route_is_said_to_be_older() {
    let board = Board::without_service();
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, board.port)).expect("the board's port is free");
    let server = spawn(move || serve_as_an_older_server(&listener));

    let output = board.sb(&["initiative", "--session", "s1", "/plan"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(
        output.stderr,
        "agent-board: the board server is older than this command and has to be restarted\n"
    );
    server.join().expect("the stand-in server ends");
}

#[test]
fn finished_says_of_a_server_without_the_route_that_it_is_older() {
    let board = Board::without_service();
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, board.port)).expect("the board's port is free");
    let server = spawn(move || serve_as_an_older_server(&listener));

    let output = board.sb(&["finished", "--session", "s1", "shipped"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(
        output.stderr,
        "agent-board: the board server is older than this command and has to be restarted\n"
    );
    server.join().expect("the stand-in server ends");
}

#[test]
fn naming_an_initiative_keeps_the_session_live() {
    let board = Board::new();
    let directory = initiative_directory();
    board.session("s1", &json!({}));
    let claude = Sleeper::start();
    let pid = claude.pid().to_string();

    let output = sb_without_terminal(
        &board,
        &["initiative", "--session", "s1", path_of(&directory)],
        &own_program_of("s1", &pid),
    );

    ok(&output);
    assert!(
        wait_until_live(&board, "s1", Duration::from_secs(5)),
        "the lifeline holds its lock"
    );
}

// ---- the program a session runs in ------------------------------------------------------

const PROGRAM_PID: &str = "CLAUDE_AGENT_BOARD_PROGRAM_PID";

/// The environment of a command that session `sid` runs in its own program, the process `pid`.
fn own_program_of<'a>(sid: &'a str, pid: &'a str) -> [(&'static str, &'a str); 3] {
    [
        ("CLAUDE_CODE_SESSION_ID", sid),
        (PROGRAM_PID, pid),
        ("CLAUDE_PID", pid),
    ]
}

/// Runs the binary with the board's environment as an orphan in a session of its own, so that no
/// process above it has a controlling terminal, however the tests were started.
fn sb_without_terminal(board: &Board, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
    const SCRIPT: &str = r#"out=$1; shift; "$@" >"$out/stdout" 2>"$out/stderr" </dev/null; echo $? >"$out/code.tmp"; mv "$out/code.tmp" "$out/code""#;
    let scratch = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a scratch directory");
    let sb = board.command(args);
    let mut command = Command::new("setsid");
    command
        .args(["-f", "sh", "-c", SCRIPT, "sh"])
        .arg(scratch.path())
        .arg(sb.get_program())
        .args(sb.get_args())
        .env_clear()
        .envs(
            sb.get_envs()
                .filter_map(|(name, value)| Some((name, value?))),
        )
        .envs(extra_env.iter().copied());
    assert!(command.status().expect("setsid runs").success());

    let code_file = scratch.path().join("code");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !code_file.exists() {
        assert!(Instant::now() < deadline, "the command did not finish");
        sleep(Duration::from_millis(20));
    }
    let read = |name: &str| fs::read_to_string(scratch.path().join(name)).expect("a captured file");
    Output {
        code: read("code").trim().parse().ok(),
        stdout: read("stdout"),
        stderr: read("stderr"),
    }
}

/// A process to stand for Claude Code, killed when the test ends.
struct Sleeper(Child);

impl Sleeper {
    fn start() -> Self {
        Self(
            Command::new("sleep")
                .arg("30")
                .stdin(Stdio::null())
                .spawn()
                .expect("sleep runs"),
        )
    }

    fn pid(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// ---- keeping a session alive -----------------------------------------------------------

fn wait_until_live(board: &Board, sid: &str, timeout: Duration) -> bool {
    let file = Store::new(board.state()).lifeline_file(sid);
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if is_live(&file).unwrap_or(false) {
            return true;
        }
        sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn an_item_keeps_its_session_live() {
    let board = Board::new();
    board.session("s1", &json!({}));
    let claude = Sleeper::start();
    let pid = claude.pid().to_string();

    let output = sb_without_terminal(
        &board,
        &["item", "--session", "s1", "a", r#"{"title": "A"}"#],
        &own_program_of("s1", &pid),
    );

    ok(&output);
    assert!(
        wait_until_live(&board, "s1", Duration::from_secs(5)),
        "the lifeline holds its lock"
    );
}

#[test]
fn only_the_sessions_own_program_starts_its_lifeline() {
    let board = Board::new();
    let claude = Sleeper::start();
    let pid = claude.pid().to_string();
    let foreign_pid = std::process::id().to_string();
    board.session("s1", &json!({}));
    let own = own_program_of("s1", &pid);
    let [current, program_pid, claude_pid] = own;

    for (what, env) in [
        ("another session is named", &own_program_of("s2", &pid)[..]),
        ("outside a session", &[program_pid, claude_pid]),
        (
            "a claude that the session started",
            &[current, (PROGRAM_PID, &foreign_pid), claude_pid],
        ),
        (
            "a claude that no session host started",
            &[current, claude_pid],
        ),
    ] {
        ok(&sb_without_terminal(
            &board,
            &["item", "--session", "s1", "a", r#"{"title": "A"}"#],
            env,
        ));

        assert!(
            !wait_until_live(&board, "s1", Duration::from_secs(1)),
            "{what}"
        );
        let lifeline = Store::new(board.state()).lifeline_file("s1");
        assert!(!lifeline.exists(), "{what}");
    }
}
