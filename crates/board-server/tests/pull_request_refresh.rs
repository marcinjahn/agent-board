//! The state and checks of open pull requests and of what plans name, as a stand-in `gh` tells
//! them.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use axum::http::StatusCode;
use board_server::{GithubSettings, PullRequestRefreshSettings};
use common::{Harness, capture_logs, logged};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::task::JoinHandle;

const SHORT_PAUSE: Duration = Duration::from_millis(20);
/// Longer than any test, so that nothing but the first round and a new item starts a round.
const ENDLESS_PAUSE: Duration = Duration::from_hours(1);
const PATIENCE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);
/// Rounds after which something that must not happen would have happened.
const SEVERAL: usize = 4;
const WRITTEN_AT: &str = "2025-12-15T06:00:00Z";
const LEAK: &str = "words only gh said";

fn url(number: u32) -> String {
    format!("https://github.com/example-owner/example-repo/pull/{number}")
}

fn pull_request(number: u32) -> Value {
    json!({
        "kind": "pr",
        "title": "Add a wombat",
        "status": "open",
        "url": url(number),
        "seq": 1,
        "updatedAt": WRITTEN_AT,
    })
}

/// The item with the fields of `more` added.
fn with(mut item: Value, more: &Value) -> Value {
    for (key, value) in more.as_object().expect("an object") {
        item[key] = value.clone();
    }
    item
}

/// The board of a session with a hook set.
fn hooked(items: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 3,
        "session": {
            "title": "S",
            "updatedAt": WRITTEN_AT,
            "derivedState": {
                "state": "working", "reason": "prompt", "since": WRITTEN_AT, "turnStartedAt": WRITTEN_AT,
            },
        },
        "items": items,
        "deliveries": {},
        "link": {
            "name": "work",
            "programPid": std::process::id(),
            "location": "cage",
            "cwd": "/work",
        },
    })
}

fn open_with_checks(conclusion: &str) -> Value {
    json!({"state": "OPEN", "statusCheckRollup": [{"conclusion": conclusion}]})
}

/// The address of a commit that a [`Gh`] knows by `number`, which no pull request of the same test
/// may have.
fn commit_url(number: u32) -> String {
    format!("https://github.com/example-owner/example-repo/commit/{number:040}")
}

fn phase_of_commit(number: u32) -> Value {
    json!({"id": number, "status": "in_progress", "commitUrl": commit_url(number)})
}

fn phase_of_pull_request(number: u32) -> Value {
    json!({"id": number, "status": "completed", "prUrl": url(number)})
}

/// A phase that is told by the checks of its pull request, since it names no commit.
fn open_phase_of_pull_request(number: u32) -> Value {
    json!({"id": number, "status": "in_progress", "prUrl": url(number)})
}

fn merged_with_checks(conclusion: &str) -> Value {
    json!({"state": "MERGED", "statusCheckRollup": [{"conclusion": conclusion}]})
}

fn commit_with_checks(state: &str) -> Value {
    json!({"data": {"repository": {"object": {"statusCheckRollup": {"state": state}}}}})
}

fn commit_without_checks() -> Value {
    json!({"data": {"repository": {"object": {"statusCheckRollup": null}}}})
}

/// A `gh` whose answers a test can change at any time, and which keeps the address and the
/// process of each of its calls. It knows a pull request by its number, and a commit by its hash
/// without the leading zeros.
struct Gh {
    directory: TempDir,
}

impl Gh {
    /// One that fails for every address.
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a directory for gh");
        fs::create_dir(directory.path().join("answers")).expect("a directory for the answers");
        let gh = Self { directory };
        let program = gh.program();
        let script = format!(
            r#"#!/bin/sh
cd '{}' || exit 1
case "$1 $2" in
  'pr view') about="${{3##*/}}" ;;
  'api graphql')
    for about in "$@"; do
      case "$about" in oid=*) break ;; esac
    done
    about="${{about#oid=}}"
    while [ "${{about#0}}" != "$about" ]; do about="${{about#0}}"; done
    ;;
  *) exit 1 ;;
esac
printf '%s %s\n' "$about" "$$" >>calls
[ -e "answers/$about" ] || exit 1
. "./answers/$about"
"#,
            gh.directory.path().display()
        );
        fs::write(&program, script).expect("the stand-in");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("an executable");
        gh
    }

    fn program(&self) -> PathBuf {
        self.directory.path().join("gh")
    }

    /// Makes calls about `number` run `script` from now on.
    fn runs(&self, number: u32, script: &str) {
        let part = self.directory.path().join("answer.part");
        fs::write(&part, script).expect("an answer");
        fs::rename(
            part,
            self.directory.path().join(format!("answers/{number}")),
        )
        .expect("the answer in place");
    }

    fn answers(&self, number: u32, answer: &Value) {
        self.runs(number, &format!("printf '%s' '{answer}'"));
    }

    /// As [`Gh::answers`], but only once [`Gh::release`] was called.
    fn holds(&self, number: u32, answer: &Value) {
        self.runs(
            number,
            &format!("while [ ! -e released ]; do sleep 0.01; done\nprintf '%s' '{answer}'"),
        );
    }

    fn release(&self) {
        fs::write(self.directory.path().join("released"), "").expect("the release");
    }

    fn fails(&self, number: u32) {
        self.runs(
            number,
            &format!("printf '{LEAK}' >&2\nprintf '{LEAK}'\nexit 1"),
        );
    }

    fn hangs(&self, number: u32) {
        self.runs(number, "exec sleep 600");
    }

    /// The number and the process of every call.
    fn calls(&self) -> Vec<(u32, u32)> {
        fs::read_to_string(self.directory.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let (number, process) = line.split_once(' ').expect("a call");
                (
                    number.parse().expect("a number"),
                    process.parse().expect("a process id"),
                )
            })
            .collect()
    }

    fn calls_about(&self, number: u32) -> usize {
        self.calls()
            .iter()
            .filter(|&&(about, _)| about == number)
            .count()
    }

    async fn until_called(&self, number: u32, times: usize) {
        until(|| self.calls_about(number) >= times, "gh to be called").await;
    }

    /// Waits until rounds that began after this call have ended.
    async fn rounds_pass(&self, number: u32) {
        self.until_called(number, self.calls_about(number) + SEVERAL)
            .await;
    }
}

async fn until(mut holds: impl FnMut() -> bool, what: &str) {
    let waiting = async {
        while !holds() {
            tokio::time::sleep(POLL).await;
        }
    };
    assert!(
        tokio::time::timeout(PATIENCE, waiting).await.is_ok(),
        "waited in vain for {what}"
    );
}

struct Desk {
    board: Harness,
    gh: Gh,
    lifelines: Vec<File>,
}

impl Desk {
    fn new(pause: Duration) -> Self {
        let gh = Gh::new();
        let board = Harness::with_pull_request_refresh(PullRequestRefreshSettings {
            github: GithubSettings {
                program: gh.program().into(),
                timeout: Duration::from_mins(5),
            },
            pause,
        });
        Self {
            board,
            gh,
            lifelines: Vec::new(),
        }
    }

    /// A live session `s` with a hook set and `items`.
    fn with_items(pause: Duration, items: &Value) -> Self {
        let mut desk = Self::new(pause);
        desk.session("s", &hooked(items));
        desk
    }

    /// Adds a session that is live as long as its lifeline, the last one, is kept.
    fn session(&mut self, sid: &str, board: &Value) {
        self.board.write_board(sid, board);
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        self.lifelines.push(lifeline);
    }

    /// Has the session name an initiative with `phases`.
    async fn name_plan(&self, sid: &str, phases: &Value) {
        let directory = self.board.path(&format!("initiatives/{sid}"));
        fs::create_dir_all(&directory).expect("an initiative directory");
        fs::write(
            directory.join("PHASES.json"),
            json!({"phases": phases}).to_string(),
        )
        .expect("the phases");
        let path = format!("/api/sessions/{sid}/initiative");
        let reply = self
            .board
            .post(&path, &json!({"directory": directory}))
            .await;
        assert_eq!(reply.status, StatusCode::OK);
    }

    /// Waits for `gh` to have been called `times`, and a while longer for a call too many.
    async fn until_calls_are(&self, times: usize) {
        until(|| self.gh.calls().len() >= times, "gh to be called").await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(self.gh.calls().len(), times);
    }

    fn start(&self) -> JoinHandle<()> {
        self.board.app.spawn_background().expect("background tasks")
    }

    fn item(&self, id: &str) -> Value {
        self.board.read_board("s")["items"][id].clone()
    }

    async fn until_item(&self, id: &str, field: &str, value: &Value) {
        until(
            || self.item(id)[field] == *value,
            &format!("{field} of {id} to be {value}"),
        )
        .await;
    }

    async fn patch_item(&self, id: &str, fields: &Value) {
        let path = format!("/api/sessions/s/items/{id}");
        let reply = self.board.patch(&path, fields).await;
        assert_eq!(reply.status, StatusCode::OK);
    }
}

#[tokio::test]
async fn an_open_item_follows_the_state_and_the_checks_of_its_pull_request() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({"pr": pull_request(42)}));
    let checks = |conclusion| json!([{"conclusion": conclusion}]);
    let answers = [
        (json!({"state": "OPEN", "isDraft": true}), "draft", None),
        (
            json!({"state": "OPEN", "statusCheckRollup": checks("")}),
            "open",
            Some("running"),
        ),
        (
            json!({"state": "OPEN", "reviewDecision": "CHANGES_REQUESTED",
                "statusCheckRollup": checks("FAILURE")}),
            "changes_requested",
            Some("failing"),
        ),
        (
            json!({"state": "OPEN", "reviewDecision": "APPROVED",
                "statusCheckRollup": checks("SUCCESS")}),
            "approved",
            Some("passing"),
        ),
        (
            json!({"state": "OPEN", "statusCheckRollup": []}),
            "open",
            None,
        ),
    ];
    desk.gh.answers(42, &answers[0].0);
    let _server = desk.start();

    for (answer, state, checks) in answers {
        desk.gh.answers(42, &answer);
        desk.until_item("pr", "prState", &json!(state)).await;

        let item = desk.item("pr");
        assert_eq!(item.get("checks"), checks.map(Value::from).as_ref());
        assert_eq!(item["prStateRead"], true);
        assert_eq!(item["status"], "open");
        assert_eq!(item["title"], "Add a wombat");
        assert_ne!(item["updatedAt"], WRITTEN_AT);
    }
    let board = desk.board.read_board("s");
    assert_eq!(board["session"]["updatedAt"], WRITTEN_AT);
    assert_eq!(board["seq"], board["items"]["pr"]["seq"]);
}

#[tokio::test]
async fn a_merged_or_closed_pull_request_closes_its_item() {
    let desk = Desk::with_items(
        SHORT_PAUSE,
        &json!({
            "merged": pull_request(1),
            "closed": pull_request(2),
            "noted": with(pull_request(3), &json!({"note": "Ready for a look."})),
        }),
    );
    desk.gh.answers(1, &json!({"state": "MERGED"}));
    desk.gh.answers(2, &json!({"state": "CLOSED"}));
    desk.gh.answers(3, &json!({"state": "MERGED"}));
    let _server = desk.start();

    for (id, status, pr_state, note) in [
        ("merged", "done", "merged", "Merged on GitHub."),
        (
            "closed",
            "dropped",
            "closed",
            "Closed on GitHub without a merge.",
        ),
        ("noted", "done", "merged", "Ready for a look."),
    ] {
        desk.until_item(id, "status", &json!(status)).await;
        let item = desk.item(id);
        assert_eq!(item["prState"], pr_state);
        assert_eq!(item["note"], note);
        assert_eq!(item["resolvedAt"], item["updatedAt"]);
        assert_ne!(item["resolvedAt"], WRITTEN_AT);
    }
}

#[tokio::test]
async fn a_state_that_was_read_is_unknown_while_it_cannot_be_read() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({"pr": pull_request(42)}));
    desk.gh.answers(42, &open_with_checks("SUCCESS"));
    let _server = desk.start();
    desk.until_item("pr", "checks", &json!("passing")).await;

    desk.gh.fails(42);
    desk.until_item("pr", "prState", &Value::Null).await;

    let item = desk.item("pr");
    for field in ["prState", "checks", "prStateRead"] {
        assert!(item.get(field).is_none(), "{field} is left in {item}");
    }
    assert_eq!(item["status"], "open");

    desk.gh.answers(42, &open_with_checks("FAILURE"));
    desk.until_item("pr", "checks", &json!("failing")).await;
    assert_eq!(desk.item("pr")["prState"], "open");
}

#[tokio::test]
async fn a_stored_state_stays_until_one_is_read() {
    let written = with(
        pull_request(42),
        &json!({"prState": "approved", "checks": "running"}),
    );
    let desk = Desk::with_items(SHORT_PAUSE, &json!({"pr": written}));
    let before = desk.board.read_board("s");
    let _server = desk.start();

    desk.gh.rounds_pass(42).await;
    assert_eq!(desk.board.read_board("s"), before);

    desk.gh.answers(42, &json!({"state": "OPEN"}));
    desk.until_item("pr", "prState", &json!("open")).await;
    assert!(desk.item("pr").get("checks").is_none());
}

#[tokio::test]
async fn a_reading_that_changes_nothing_leaves_the_board_as_it_is() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({"pr": pull_request(42)}));
    desk.gh.answers(42, &open_with_checks("SUCCESS"));
    let _server = desk.start();
    desk.until_item("pr", "checks", &json!("passing")).await;
    let before = desk.board.read_board("s");

    desk.gh.rounds_pass(42).await;

    assert_eq!(desk.board.read_board("s"), before);
}

#[tokio::test]
async fn only_open_pull_requests_of_live_sessions_with_a_hook_set_are_read() {
    let mut desk = Desk::with_items(
        SHORT_PAUSE,
        &json!({
            "open": pull_request(1),
            "done": with(pull_request(2), &json!({"status": "done"})),
            "dropped": with(pull_request(3), &json!({"status": "dropped"})),
            "deploy": with(pull_request(4), &json!({"kind": "deploy"})),
            "elsewhere": with(pull_request(5), &json!({"url": "https://example.com/pull/5"})),
        }),
    );
    let mut unlinked = hooked(&json!({"pr": pull_request(6)}));
    unlinked.as_object_mut().expect("a board").remove("link");
    desk.session("unlinked", &unlinked);
    let mut without_hooks = hooked(&json!({"pr": pull_request(7)}));
    without_hooks["session"]
        .as_object_mut()
        .expect("a session")
        .remove("derivedState");
    desk.session("without-hooks", &without_hooks);
    desk.board
        .write_board("ended", &hooked(&json!({"pr": pull_request(8)})));
    desk.gh.answers(1, &json!({"state": "OPEN"}));
    let _server = desk.start();

    desk.gh.rounds_pass(1).await;

    let read: Vec<u32> = desk.gh.calls().iter().map(|&(number, _)| number).collect();
    assert_eq!(read, vec![1; read.len()]);
}

#[tokio::test]
async fn one_reading_serves_every_item_with_the_address() {
    let mut desk = Desk::with_items(ENDLESS_PAUSE, &json!({"pr": pull_request(42)}));
    let shouted = url(42).replace("example-owner", "Example-Owner");
    desk.session(
        "other",
        &hooked(&json!({"pr": with(pull_request(42), &json!({"url": shouted}))})),
    );
    desk.gh.answers(42, &json!({"state": "OPEN"}));
    let _server = desk.start();

    desk.until_item("pr", "prState", &json!("open")).await;
    until(
        || desk.board.read_board("other")["items"]["pr"]["prState"] == "open",
        "the other board",
    )
    .await;

    assert_eq!(desk.gh.calls_about(42), 1);
}

#[tokio::test]
async fn at_most_four_pull_requests_are_read_at_once() {
    let items: serde_json::Map<String, Value> = (1..=6)
        .map(|number| (format!("pr-{number}"), pull_request(number)))
        .collect();
    let desk = Desk::with_items(ENDLESS_PAUSE, &items.into());
    for number in 1..=6 {
        desk.gh.holds(number, &json!({"state": "OPEN"}));
    }
    let _server = desk.start();

    until(|| desk.gh.calls().len() >= 4, "four calls").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(desk.gh.calls().len(), 4);

    desk.gh.release();
    for number in 1..=6 {
        desk.until_item(&format!("pr-{number}"), "prState", &json!("open"))
            .await;
    }
}

#[tokio::test]
async fn an_answer_is_written_only_where_it_still_applies() {
    let mut desk = Desk::with_items(
        ENDLESS_PAUSE,
        &json!({
            "closed": pull_request(42),
            "removed": pull_request(42),
            "moved": pull_request(42),
            "kept": pull_request(42),
        }),
    );
    desk.session("ending", &hooked(&json!({"pr": pull_request(42)})));
    let ending = desk.board.read_board("ending");
    desk.gh.holds(42, &json!({"state": "MERGED"}));
    let _server = desk.start();
    desk.gh.until_called(42, 1).await;

    desk.patch_item("closed", &json!({"status": "dropped"}))
        .await;
    desk.patch_item("moved", &json!({"url": url(43)})).await;
    let mut board = desk.board.read_board("s");
    board["items"]
        .as_object_mut()
        .expect("items")
        .remove("removed");
    desk.board.write_board("s", &board);
    desk.lifelines.pop();
    let before = board;
    desk.gh.release();
    desk.until_item("kept", "status", &json!("done")).await;

    let items = &desk.board.read_board("s")["items"];
    assert_eq!(items["closed"], before["items"]["closed"]);
    assert_eq!(items["moved"], before["items"]["moved"]);
    assert!(items.get("removed").is_none());
    assert_eq!(desk.board.read_board("ending"), ending);
}

#[tokio::test]
async fn the_board_answers_and_stops_at_once_while_gh_hangs() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({"pr": pull_request(42)}));
    desk.gh.hangs(42);
    let server = desk.start();
    desk.gh.until_called(42, 1).await;
    let (_, process) = desk.gh.calls()[0];

    let changed = tokio::time::timeout(
        Duration::from_secs(2),
        desk.patch_item("pr", &json!({"title": "Add two wombats"})),
    )
    .await;
    assert!(changed.is_ok(), "the board waited for gh");

    desk.board.app.shutdown().cancel();
    tokio::time::timeout(Duration::from_secs(2), server)
        .await
        .expect("the refresh waited for gh")
        .expect("no panic");
    until(|| has_ended(process), "gh to be killed").await;
}

/// Whether the process is gone, or is left only for its parent to collect.
fn has_ended(process: u32) -> bool {
    fs::read_to_string(format!("/proc/{process}/stat")).map_or(true, |stat| stat.contains(") Z "))
}

#[tokio::test]
async fn a_new_automatic_item_is_read_without_waiting_for_the_next_round() {
    let desk = Desk::with_items(ENDLESS_PAUSE, &json!({"pr": pull_request(1)}));
    desk.gh.answers(1, &json!({"state": "OPEN"}));
    desk.gh
        .answers(42, &json!({"state": "OPEN", "isDraft": true}));
    let _server = desk.start();
    desk.until_item("pr", "prState", &json!("open")).await;

    let event = json!({
        "name": "work",
        "event": "PostToolUse",
        "at": "2025-12-15T07:00:00.000Z",
        "tool": "Bash",
        "pullRequest": {"url": url(42), "repo": "example-owner/example-repo", "number": 42},
    });
    let reply = desk.board.post("/api/sessions/s/events", &event).await;
    assert_eq!(reply.status, StatusCode::OK);

    until(
        || {
            desk.board.read_board("s")["items"]
                .as_object()
                .expect("items")
                .values()
                .any(|item| item["url"] == url(42) && item["prState"] == "draft")
        },
        "the new item to be read",
    )
    .await;
}

#[tokio::test]
async fn a_pull_request_that_cannot_be_read_is_logged_when_that_starts() {
    capture_logs();
    let desk = Desk::with_items(SHORT_PAUSE, &json!({"pr": pull_request(977)}));
    desk.gh.fails(977);
    let logged_failures = || {
        logged()
            .lines()
            .filter(|line| line.contains(&url(977)))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let _server = desk.start();
    let failure = format!(
        "cannot read {} from GitHub: gh failed: exit status: 1",
        url(977)
    );

    desk.gh.rounds_pass(977).await;
    assert_eq!(logged_failures(), [failure.as_str()]);

    desk.gh.answers(977, &json!({"state": "OPEN"}));
    desk.until_item("pr", "prState", &json!("open")).await;
    desk.gh.fails(977);
    desk.gh.rounds_pass(977).await;
    assert_eq!(logged_failures(), [failure.as_str(), failure.as_str()]);
    assert!(!logged().contains(LEAK));
}

#[tokio::test]
async fn what_a_plan_names_is_read_until_the_answer_is_final() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({}));
    desk.name_plan(
        "s",
        &json!([
            phase_of_pull_request(1),
            phase_of_pull_request(2),
            phase_of_pull_request(3),
            phase_of_pull_request(4),
            open_phase_of_pull_request(5),
            open_phase_of_pull_request(6),
            open_phase_of_pull_request(7),
            phase_of_commit(501),
            phase_of_commit(502),
            phase_of_commit(503),
            phase_of_commit(504),
            phase_of_commit(505),
        ]),
    )
    .await;
    desk.gh.answers(1, &json!({"state": "MERGED"}));
    desk.gh.answers(2, &json!({"state": "CLOSED"}));
    desk.gh.answers(3, &json!({"state": "OPEN"}));
    desk.gh.answers(4, &merged_with_checks(""));
    desk.gh.answers(5, &merged_with_checks(""));
    desk.gh.answers(6, &merged_with_checks("SUCCESS"));
    desk.gh.answers(7, &json!({"state": "MERGED"}));
    desk.gh.answers(501, &commit_with_checks("SUCCESS"));
    desk.gh.answers(502, &commit_with_checks("FAILURE"));
    desk.gh.answers(503, &commit_with_checks("PENDING"));
    desk.gh.answers(504, &commit_without_checks());
    desk.gh.fails(505);
    let _server = desk.start();

    for asked_again in [3, 5, 502, 503, 504, 505] {
        desk.gh.until_called(asked_again, SEVERAL).await;
    }

    for is_final in [1, 2, 4, 6, 7, 501] {
        assert_eq!(desk.gh.calls_about(is_final), 1, "{is_final}");
    }
}

#[tokio::test]
async fn failed_checks_are_asked_about_until_a_new_run_has_passed() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({}));
    desk.name_plan(
        "s",
        &json!([
            phase_of_commit(501),
            open_phase_of_pull_request(5),
            phase_of_commit(502),
        ]),
    )
    .await;
    desk.gh.answers(501, &commit_with_checks("FAILURE"));
    desk.gh.answers(5, &merged_with_checks("FAILURE"));
    desk.gh.answers(502, &commit_with_checks("PENDING"));
    let _server = desk.start();
    for failed in [501, 5] {
        desk.gh.until_called(failed, SEVERAL).await;
    }

    desk.gh.answers(501, &commit_with_checks("SUCCESS"));
    desk.gh.answers(5, &merged_with_checks("SUCCESS"));
    desk.gh.rounds_pass(502).await;

    let calls = [501, 5].map(|number| desk.gh.calls_about(number));
    desk.gh.rounds_pass(502).await;
    assert_eq!([501, 5].map(|number| desk.gh.calls_about(number)), calls);
}

#[tokio::test]
async fn one_reading_serves_an_item_and_a_plan() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({"pr": pull_request(42)}));
    desk.name_plan(
        "s",
        &json!([phase_of_pull_request(42), phase_of_commit(501)]),
    )
    .await;
    desk.gh.answers(42, &json!({"state": "MERGED"}));
    desk.gh.answers(501, &commit_with_checks("PENDING"));
    let _server = desk.start();

    desk.until_item("pr", "status", &json!("done")).await;
    desk.gh.rounds_pass(501).await;

    assert_eq!(desk.gh.calls_about(42), 1);
}

#[tokio::test]
async fn at_most_thirty_addresses_of_plans_are_read_in_a_round_and_each_has_its_turn() {
    let desk = Desk::with_items(ENDLESS_PAUSE, &json!({"pr": pull_request(1)}));
    let phases: Vec<Value> = (501..=535).map(phase_of_commit).collect();
    desk.name_plan("s", &phases.into()).await;
    desk.gh.answers(1, &json!({"state": "OPEN"}));
    desk.gh.answers(42, &json!({"state": "OPEN"}));
    for number in 501..=535 {
        desk.gh.answers(number, &commit_with_checks("PENDING"));
    }
    let _server = desk.start();

    desk.until_calls_are(1 + 30).await;
    for number in 501..=535 {
        let expected = usize::from(number <= 530);
        assert_eq!(desk.gh.calls_about(number), expected, "{number}");
    }

    let event = json!({
        "name": "work",
        "event": "PostToolUse",
        "at": "2025-12-15T07:00:00.000Z",
        "tool": "Bash",
        "pullRequest": {"url": url(42), "repo": "example-owner/example-repo", "number": 42},
    });
    let reply = desk.board.post("/api/sessions/s/events", &event).await;
    assert_eq!(reply.status, StatusCode::OK);

    desk.until_calls_are(1 + 30 + 2 + 30).await;
    for number in 501..=535 {
        let expected = if number <= 525 { 2 } else { 1 };
        assert_eq!(desk.gh.calls_about(number), expected, "{number}");
    }
    assert_eq!(desk.gh.calls_about(1), 2);
    assert_eq!(desk.gh.calls_about(42), 1);
}

#[tokio::test]
async fn a_missing_gh_is_logged_once_for_an_address_of_a_plan_and_asked_when_it_is_there() {
    capture_logs();
    let desk = Desk::with_items(SHORT_PAUSE, &json!({}));
    desk.name_plan("s", &json!([phase_of_commit(978)])).await;
    desk.gh.answers(978, &commit_with_checks("SUCCESS"));
    let away = desk.gh.program().with_extension("away");
    fs::rename(desk.gh.program(), &away).expect("the stand-in away");
    let failure = format!(
        "cannot read {} from GitHub: gh could not be started: entity not found",
        commit_url(978)
    );
    let logged_failures = || {
        logged()
            .lines()
            .filter(|line| line.contains(&commit_url(978)))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let _server = desk.start();

    until(|| !logged_failures().is_empty(), "the failure").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(logged_failures(), [failure]);
    assert_eq!(desk.gh.calls().len(), 0);

    fs::rename(away, desk.gh.program()).expect("the stand-in back");
    desk.until_calls_are(1).await;
}

#[tokio::test]
async fn the_plan_of_a_session_that_is_not_live_is_not_read_for() {
    let desk = Desk::with_items(SHORT_PAUSE, &json!({}));
    desk.name_plan("s", &json!([phase_of_commit(501)])).await;
    desk.board.write_board("ended", &hooked(&json!({})));
    desk.name_plan(
        "ended",
        &json!([phase_of_commit(502), phase_of_pull_request(2)]),
    )
    .await;
    desk.gh.answers(501, &commit_with_checks("PENDING"));
    let _server = desk.start();

    desk.gh.rounds_pass(501).await;

    let calls = desk.gh.calls();
    assert!(calls.len() >= SEVERAL);
    assert_eq!(desk.gh.calls_about(502) + desk.gh.calls_about(2), 0);
}
