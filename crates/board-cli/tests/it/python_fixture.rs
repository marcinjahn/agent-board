//! `tests/support.py`, the Python fixture that outside tests, such as those of `deploy-watch`,
//! load by file path to run a real board. Each test runs a Python test module against a fake
//! checkout that holds a copy of the fixture, with nothing in the environment but `PATH` and a
//! temporary home.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;
use std::process::Command as StdCommand;
use std::time::Duration;

use crate::common::{Board, Output};
use assert_cmd::Command;
use tempfile::TempDir;

/// Loads the fixture the way `deploy-watch` does and uses the surface it uses.
const FIXTURE_TESTS: &str = r#"
import importlib.util
import socket
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "board_test_support", Path(CHECKOUT) / "tests" / "support.py"
)
board_support = importlib.util.module_from_spec(spec)
spec.loader.exec_module(board_support)


class FixtureTest(board_support.BoardTestCase):
    def setUp(self):
        super().setUp()
        print(f"port: {self.port}", flush=True)

    def live(self, sid):
        sessions = self.api("GET", "board")["sessions"]
        return next(session for session in sessions if session["id"] == sid)["live"]

    def test_the_environment_names_the_port_the_board_answers_on(self):
        self.assertEqual(self.env["AGENT_BOARD_PORT"], str(self.port))
        self.assertEqual(self.api("GET", "board")["sessions"], [])

    def test_a_session_and_an_item_are_on_the_board_file(self):
        self.session("s1", title="test session")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")
        self.assertIn("merge-pr-1", self.board_file("s1").read_text())

    def test_a_session_is_live_until_it_ends(self):
        self.session("s1")
        self.assertFalse(self.live("s1"))
        self.make_live("s1")
        self.assertTrue(self.live("s1"))
        self.make_ended("s1")
        self.assertFalse(self.live("s1"))

    def test_a_deploy_request_of_the_deploy_owner_reaches_a_board_without_a_hub(self):
        self.assertIn(f"/{board_support.DEPLOY_OWNER}/", board_support.pull_url())
        self.assertEqual(self.request_deploy(board_support.pull_url())[0], 503)

    def test_rows_made_by_the_verbs_are_on_the_board(self):
        self.session("hub", title="deploy hub")
        self.sb_ok("deployment", "hub", "--session", "hub")
        url = board_support.pull_url("shop", 42, "example-org")
        row = self.sb_ok("deployment", "add", "--session", "hub", url).strip()
        self.sb_ok("deployment", "state", "--session", "hub", row, "deploying")
        items = {item["id"]: item for item in self.show("hub")["items"]}
        self.assertEqual(items["deploy-shop-42"]["deployState"], "deploying")
        self.assertIn(row, self.board_file("hub").read_text())

    def test_a_deploy_item_is_a_row_in_whatever_state_it_is_written(self):
        self.session("hub", title="deploy hub")
        url = board_support.pull_url("shop", 42, "example-org")
        for state, note in (("queued", ""), ("needs_you", "approve"), ("requested", ""), ("failed", "red")):
            self.item("hub", "deploy-shop-42", kind="deploy", url=url, deployState=state, note=note)
            [row] = self.show("hub")["items"]
            self.assertEqual(
                (row["kind"], row["url"], row["deployState"], row.get("note", "")),
                ("deploy", url, state, note),
            )

    def test_each_kind_of_caller_is_shown_by_its_credential(self):
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")
        self.assertEqual(self.request_deploy(board_support.pull_url())[0], 503)

        self.assertIn(board_support.FIXTURE_DEVICE, self.sb_ok("devices"))
        record = self.sb_ok("callers").splitlines()
        [deploy] = [line for line in record if "POST /api/deploy-requests" in line]
        self.assertIn("device token", deploy)
        self.assertTrue(any("  session key  " in line for line in record), record)
        self.assertFalse(any("dead session key" in line for line in record), record)
        self.assertEqual(self.events("device_paired")[0]["device"], board_support.FIXTURE_DEVICE)
        self.assertNotIn("device_paired", [event["event"] for event in self.events()])
        # No assertion here may print the key.
        self.assertTrue(self.session_key().startswith("abs_"))
        self.assertFalse(self.session_key() in self.env.values())

    def test_the_stand_in_session_ends_with_the_test(self):
        # Cleanups run last in, first out, so this one runs after the session's.
        self.addCleanup(lambda: self.assertIsNotNone(self._session_launcher.poll()))
        self.session_key()

    def test_a_free_port_can_be_bound(self):
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", board_support.free_port()))
"#;

struct Run {
    output: Output,
    ports: Vec<u16>,
}

/// Runs the Python test module against a checkout, from a directory of its own and with an
/// environment of nothing but `PATH` and `home`, so that nothing of the real one reaches the board.
fn run_fixture_tests(board: &Board, unittest_args: &[&str]) -> Run {
    let dir = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a temporary directory");
    let checkout = serde_json::to_string(board.checkout()).expect("the checkout as a literal");
    fs::write(
        dir.path().join("fixture_tests.py"),
        format!("CHECKOUT = {checkout}\n{FIXTURE_TESTS}"),
    )
    .expect("the test module");
    let mut command = StdCommand::new("python3");
    // `-I` leaves the working directory off the import path, so the module is found by discovery.
    command
        .args([
            "-I",
            "-m",
            "unittest",
            "discover",
            "-v",
            "-s",
            ".",
            "-p",
            "fixture_tests.py",
        ])
        .args(unittest_args)
        .current_dir(dir.path())
        .env_clear()
        .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
        .env("HOME", board.home());
    let output = Command::from_std(command)
        .timeout(Duration::from_secs(120))
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 on stdout");
    let ports = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("port: ")?.parse().ok())
        .collect();
    Run {
        output: Output {
            code: output.status.code(),
            stdout,
            stderr: String::from_utf8(output.stderr).expect("UTF-8 on stderr"),
        },
        ports,
    }
}

/// A checkout without the board's server entry, with a copy of the workspace's fixture in it.
fn board_with_fixture() -> Board {
    let board = Board::without_service();
    fs::create_dir(board.checkout().join("tests")).expect("the tests directory");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/support.py"),
        board.checkout().join("tests/support.py"),
    )
    .expect("a copy of the fixture");
    board
}

fn answers(port: u16) -> bool {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok()
}

#[test]
fn the_fixture_runs_a_real_board_for_the_tests_that_load_it() {
    let board = board_with_fixture();

    let run = run_fixture_tests(&board, &[]);

    assert!(
        run.output.success() && run.output.stderr.contains("\nOK"),
        "the fixture tests failed: {:?}",
        run.output
    );
    assert_eq!(
        run.ports.len(),
        9,
        "every test printed its port: {:?}",
        run.output
    );
    for port in run.ports {
        assert!(!answers(port), "port {port} is still answered");
    }
}

#[test]
fn the_fixture_starts_the_board_only_through_the_entry_of_the_checkout() {
    let board = board_with_fixture();
    fs::remove_file(board.checkout().join(".bin/agent-board")).expect("no binary");

    // One test is enough to start a board.
    let run = run_fixture_tests(&board, &["-k", "environment"]);

    assert!(!run.output.success(), "the tests passed: {:?}", run.output);
    let text = format!("{}{}", run.output.stdout, run.output.stderr);
    assert!(
        text.contains("missing; run the install step"),
        "the entry did not report the missing binary: {:?}",
        run.output
    );
    for port in run.ports {
        assert!(!answers(port), "port {port} is answered");
    }
}
