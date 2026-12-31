//! Reading the usage of the Claude subscriptions, with stand-ins for `systemd-run`, `systemctl`
//! and `cswap`.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use board_server::UsageRunSettings;
use board_server::test_support::{UsageSnapshot, usage};
use jiff::Timestamp;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::task::JoinHandle;

use crate::common::{Harness, capture_logs, logged};

pub(crate) const SHORT: Duration = Duration::from_millis(50);
/// Longer than any test, so that only the run at start happens.
const ENDLESS: Duration = Duration::from_hours(1);
const PATIENCE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);
const UNIT: &str = "agent-board-usage";
const PATH_MARKER: &str = "marker-in-path";
const NOW: &str = "2030-01-01T04:00:00Z";

/// A `systemd-run`, which runs one program at a time under a unit's name and keeps its arguments, a
/// `systemctl` that knows the living unit, and a `cswap` whose answer a test can change and hold
/// back.
pub(crate) struct UserManager {
    directory: TempDir,
}

impl UserManager {
    pub(crate) fn new() -> Self {
        let directory = tempfile::tempdir().expect("a directory for the stand-ins");
        let manager = Self { directory };
        fs::create_dir(manager.path("units")).expect("a directory for the units");
        fs::create_dir(manager.path(PATH_MARKER)).expect("a directory for the tool");
        // As the real one, it refuses a living name, and a run outlives its client.
        manager.script(
            "systemd-run",
            r#"printf '%s\n' "$@" >arguments
printf '%s' "${XDG_DATA_HOME-unset}" >data-home
unit=
while [ $# -gt 0 ] && [ "$1" != -- ]; do
  case "$1" in --unit=*) unit="${1#--unit=}" ;; esac
  shift
done
shift
echo $$ >>clients
if ! mkdir "units/$unit" 2>/dev/null; then
  echo "Failed to start transient service unit: Unit $unit.service was already loaded" >&2
  echo $$ >>refused
  exit 1
fi
( "$@"; code=$?; rmdir "units/$unit"; exit $code ) &
wait $!
"#,
        );
        manager.script(
            "systemctl",
            r#"[ -e question ] || printf '%s\n' "$@" >question
[ ! -e manager-is-out ] || exit 1
if [ -d "units/${3%.service}" ]; then
  printf 'LoadState=loaded\nActiveState=active\nSubState=running\nMainPID=1\n'
else
  printf 'LoadState=not-found\nActiveState=inactive\nSubState=dead\nMainPID=0\n'
fi
"#,
        );
        manager.script(
            &format!("{PATH_MARKER}/cswap"),
            "echo $$ >>runs\n. ./answer\n",
        );
        manager.answers(&accounts("example-one"));
        manager
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.path(name);
        let directory = self.directory.path().display();
        let script = format!("#!/bin/sh\ncd '{directory}' || exit 1\n{body}");
        fs::write(&path, script).expect("a stand-in");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("an executable");
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    pub(crate) fn tool(&self) -> String {
        text(&self.path(PATH_MARKER).join("cswap"))
    }

    pub(crate) fn settings(&self) -> UsageRunSettings {
        UsageRunSettings {
            systemd_run: text(&self.path("systemd-run")),
            systemctl: text(&self.path("systemctl")),
            data_home: None,
            clock: Arc::new(now),
            ..UsageRunSettings::default()
        }
    }

    /// Makes later runs go through `script`.
    fn runs_script(&self, script: &str) {
        let part = self.path("answer.part");
        fs::write(&part, script).expect("an answer");
        fs::rename(part, self.path("answer")).expect("the answer in place");
    }

    pub(crate) fn answers(&self, answer: &Value) {
        self.runs_script(&format!("printf '%s' '{answer}'"));
    }

    /// As [`UserManager::answers`], but only once [`UserManager::release`] was called.
    fn holds(&self, answer: &Value) {
        self.holds_script(&format!("printf '%s' '{answer}'"));
    }

    /// As [`UserManager::runs_script`], but `script` waits for [`UserManager::release`].
    fn holds_script(&self, script: &str) {
        fs::write(self.path("held"), "").expect("the hold");
        self.runs_script(&format!(
            "echo $$ >>held-runs\nwhile [ -e held ]; do sleep 0.01; done\n{script}"
        ));
    }

    fn release(&self) {
        let _ = fs::remove_file(self.path("held"));
    }

    /// The processes a stand-in listed in the file `name`.
    fn processes(&self, name: &str) -> Vec<i32> {
        fs::read_to_string(self.path(name))
            .unwrap_or_default()
            .lines()
            .map(|line| line.parse().expect("a process id"))
            .collect()
    }

    fn clients(&self) -> Vec<i32> {
        self.processes("clients")
    }

    fn runs(&self) -> Vec<i32> {
        self.processes("runs")
    }

    /// Waits, with no need of a runtime, for every stand-in to end, and tells whether all did.
    fn wait_for_stand_ins(&self) -> bool {
        let is_left = || {
            let processes = [self.clients(), self.runs()].concat();
            processes.into_iter().any(is_running)
        };
        let deadline = std::time::Instant::now() + PATIENCE;
        while is_left() && std::time::Instant::now() < deadline {
            std::thread::sleep(POLL);
        }
        !is_left()
    }
}

impl Drop for UserManager {
    fn drop(&mut self) {
        self.release();
        let have_ended = self.wait_for_stand_ins();
        if !std::thread::panicking() {
            assert!(have_ended, "a stand-in is still running");
        }
    }
}

/// Whether the process exists and has not ended, which one that nobody waited for has.
fn is_running(process: i32) -> bool {
    fs::read_to_string(format!("/proc/{process}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(") ")
            .is_some_and(|(_, rest)| !rest.starts_with(['Z', 'X']))
    })
}

fn text(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").to_owned()
}

fn now() -> Timestamp {
    NOW.parse().expect("a timestamp")
}

/// A clock that stands still until a test moves it.
#[derive(Clone)]
pub(crate) struct Clock(Arc<Mutex<Timestamp>>);

impl Clock {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(now())))
    }

    pub(crate) fn time(&self) -> Timestamp {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn move_to(&self, time: &str) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = time.parse().expect("a timestamp");
    }
}

fn accounts(alias: &str) -> Value {
    json!({
        "schemaVersion": 1,
        "accounts": [{
            "number": 1,
            "alias": alias,
            "usageStatus": "ok",
            "usage": {"fiveHour": {"pct": 11.0, "resetsAt": "2030-01-01T05:00:00Z"}},
            "usageAgeSeconds": 1.0,
        }],
    })
}

pub(crate) async fn until(mut holds: impl FnMut() -> bool, what: &str) {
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

/// A board that reads the usage through a [`UserManager`].
pub(crate) struct Reader {
    pub(crate) board: Harness,
    background: JoinHandle<()>,
}

impl Reader {
    fn start(manager: &UserManager, refresh: Duration) -> Self {
        Self::start_with(manager.tool(), refresh, manager.settings())
    }

    pub(crate) fn start_with(
        command: String,
        refresh: Duration,
        settings: UsageRunSettings,
    ) -> Self {
        let board = Harness::with_usage_runs(
            |config| {
                config.usage.enabled = true;
                config.usage.command = command;
                config.usage.refresh = refresh;
            },
            settings,
        );
        let background = board.app.spawn_background().expect("background tasks");
        Self { board, background }
    }

    pub(crate) fn usage(&self) -> UsageSnapshot {
        usage(&self.board.app)
    }

    /// The label of the first account of the last reading.
    fn label(&self) -> Option<String> {
        let (reading, _) = self.usage().last?;
        Some(reading.accounts.first()?.label.to_string())
    }

    fn failure(&self) -> Option<String> {
        Some(self.usage().failure?.to_string())
    }

    pub(crate) async fn until_label(&self, label: &str) {
        until(|| self.label().as_deref() == Some(label), label).await;
    }

    async fn until_failure(&self, reason: &str) {
        until(|| self.failure().as_deref() == Some(reason), reason).await;
    }

    /// Stops the server, which must not wait for a run.
    pub(crate) async fn stop(self) {
        self.board.app.shutdown().cancel();
        tokio::time::timeout(PATIENCE, self.background)
            .await
            .expect("the background tasks end at once")
            .expect("no background task panics");
    }
}

/// The arguments of `systemd-run` for `tool`, with those of `more` added.
fn expected_arguments(tool: &str, more: &[&str]) -> String {
    let mut arguments = vec![
        "--user",
        "--quiet",
        "--collect",
        "--pipe",
        "--wait",
        "--service-type=exec",
        "--expand-environment=no",
        "--unit=agent-board-usage",
        "--description=Agent board: usage reading",
        "-p",
        "RuntimeMaxSec=900",
        "-p",
        "KillSignal=SIGINT",
        "-p",
        "TimeoutStopSec=240",
        "-p",
        "UnsetEnvironment=CLAUDE_CONFIG_DIR CLAUDE_SECURESTORAGE_CONFIG_DIR",
        "--setenv=HOME",
    ];
    arguments.extend(more);
    arguments.extend(["--", tool, "list", "--json", ""]);
    arguments.join("\n")
}

#[tokio::test]
async fn a_run_is_a_unit_with_fixed_arguments_and_only_the_home_directory() {
    let manager = UserManager::new();
    let reader = Reader::start(&manager, ENDLESS);
    reader.until_label("example-one").await;

    let arguments = fs::read_to_string(manager.path("arguments")).expect("arguments");
    assert_eq!(arguments, expected_arguments(&manager.tool(), &[]));
    let data_home = fs::read_to_string(manager.path("data-home")).expect("a data home");
    assert_eq!(data_home, "unset");
}

#[tokio::test]
async fn a_run_is_given_the_data_home_of_a_server_that_has_one() {
    let manager = UserManager::new();
    let settings = UsageRunSettings {
        data_home: Some(OsString::from("/srv/data")),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), ENDLESS, settings);
    reader.until_label("example-one").await;

    let arguments = fs::read_to_string(manager.path("arguments")).expect("arguments");
    assert_eq!(
        arguments,
        expected_arguments(&manager.tool(), &["--setenv=XDG_DATA_HOME"])
    );
    let data_home = fs::read_to_string(manager.path("data-home")).expect("a data home");
    assert_eq!(data_home, "/srv/data");
}

#[tokio::test]
async fn a_command_without_a_path_is_looked_up_on_the_path_of_the_server() {
    let manager = UserManager::new();
    let board = Harness::with_usage_runs(
        |config| {
            config.usage.enabled = true;
            config.search_path = Some(manager.path(PATH_MARKER).into());
        },
        manager.settings(),
    );
    let _background = board.app.spawn_background();
    until(|| usage(&board.app).last.is_some(), "a reading").await;

    let arguments = fs::read_to_string(manager.path("arguments")).expect("arguments");
    assert_eq!(arguments, expected_arguments(&manager.tool(), &[]));
}

#[tokio::test(start_paused = true)]
async fn nothing_runs_while_the_usage_is_off() {
    let manager = UserManager::new();
    let board = Harness::with_usage_runs(
        |config| {
            config.usage.command = manager.tool();
            config.usage.refresh = SHORT;
        },
        manager.settings(),
    )
    .reading_titles_every(ENDLESS);
    let _background = board.app.spawn_background();

    tokio::time::sleep(ENDLESS).await;

    assert_eq!(usage(&board.app), UsageSnapshot::default());
    assert_eq!(
        board.get("/api/usage").await.json(),
        json!({"enabled": false})
    );
    assert_eq!(
        board.get("/api/waiting").await.json(),
        json!({"version": 1, "total": 0, "groups": []})
    );
    assert_eq!(manager.clients(), Vec::<i32>::new());
}

#[tokio::test]
async fn a_request_neither_waits_for_a_run_nor_starts_one() {
    let manager = UserManager::new();
    manager.holds(&accounts("example-one"));
    let reader = Reader::start(&manager, ENDLESS);
    until(|| !manager.runs().is_empty(), "the run").await;

    assert_eq!(
        reader.board.get("/api/usage").await.json(),
        json!({
            "enabled": true,
            "state": "no_reading_yet",
            "intervalMinutes": 60,
            "activeWithinMinutes": 180,
            "warnAtPercent": 80,
        })
    );
    manager.release();
    reader.until_label("example-one").await;
    for _ in 0..50 {
        assert_eq!(reader.board.get("/api/usage").await.json()["state"], "ok");
    }
    reader.board.get("/api/board").await;
    // A run that a request had started would have shown by now.
    tokio::time::sleep(6 * SHORT).await;

    assert_eq!(manager.clients().len(), 1);
}

#[tokio::test]
async fn a_request_tells_ages_by_the_clock_of_the_readings() {
    let manager = UserManager::new();
    let clock = Clock::new();
    let reading_clock = clock.clone();
    let settings = UsageRunSettings {
        clock: Arc::new(move || reading_clock.time()),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), Duration::from_mins(5), settings);
    reader.until_label("example-one").await;

    clock.move_to("2030-01-01T04:10:00Z");
    assert_eq!(
        reader.board.get("/api/usage").await.json(),
        json!({
            "enabled": true,
            "state": "ok",
            "intervalMinutes": 5,
            "activeWithinMinutes": 20,
            "warnAtPercent": 80,
            "readSecondsAgo": 600,
            "accounts": [{
                "label": "example-one",
                "status": "ok",
                "ageSeconds": 601,
                "fiveHour": {"percent": 11.0, "resetsAt": "2030-01-01T05:00:00Z"},
            }],
            "accountsLeftOut": 0,
        })
    );

    clock.move_to("2030-01-01T05:00:00Z");
    let answer = reader.board.get("/api/usage").await.json();
    assert_eq!(answer["state"], "stale");
    assert_eq!(answer["reason"], "no_recent_run");
    assert_eq!(answer["accounts"][0]["fiveHour"], json!({"ended": true}));
}

#[tokio::test]
async fn the_waiting_summary_tells_the_usage_by_the_clock_of_the_readings() {
    let manager = UserManager::new();
    let clock = Clock::new();
    let reading_clock = clock.clone();
    let settings = UsageRunSettings {
        clock: Arc::new(move || reading_clock.time()),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), Duration::from_mins(5), settings);
    reader.until_label("example-one").await;

    clock.move_to("2030-01-01T04:10:00Z");

    assert_eq!(
        reader.board.get("/api/waiting").await.json(),
        json!({
            "version": 1,
            "total": 0,
            "groups": [],
            "usage": {
                "state": "ok",
                "words": "Read 10 min ago",
                "accounts": [{
                    "label": "example-one",
                    "onBar": true,
                    "fiveHour": {"figure": "11%", "resets": "resets in 50 min"},
                    "sevenDay": {"figure": "–"},
                }],
                "accountsLeftOut": 0,
                "bar": {
                    "label": "example-one",
                    "fiveHour": "11%",
                    "sevenDay": "–",
                    "dimmed": true,
                    "words": "example-one: 5 hours 11%, resets in 50 min; week –; \
                              whether it is in use is not known",
                },
            },
        })
    );
}

#[tokio::test]
async fn the_waiting_summary_neither_waits_for_a_run_nor_starts_one() {
    let manager = UserManager::new();
    manager.holds(&accounts("example-one"));
    let reader = Reader::start(&manager, ENDLESS);
    until(|| !manager.runs().is_empty(), "the run").await;

    assert_eq!(
        reader.board.get("/api/waiting").await.json()["usage"],
        json!({"state": "no_reading_yet", "words": "The usage has not been read yet"})
    );
    manager.release();
    reader.until_label("example-one").await;
    for _ in 0..50 {
        let answer = reader.board.get("/api/waiting").await.json();
        assert_eq!(answer["usage"]["state"], "ok");
    }
    // A run that a request had started would have shown by now.
    tokio::time::sleep(6 * SHORT).await;

    assert_eq!(manager.clients().len(), 1);
}

#[tokio::test]
async fn an_account_whose_use_rose_between_readings_is_active() {
    let manager = UserManager::new();
    let clock = Clock::new();
    let reading_clock = clock.clone();
    let settings = UsageRunSettings {
        clock: Arc::new(move || reading_clock.time()),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), SHORT, settings);
    reader.until_label("example-one").await;
    let mut higher = accounts("example-two");
    higher["accounts"][0]["usage"]["fiveHour"]["pct"] = json!(12.0);
    manager.answers(&higher);
    // Otherwise a run with the lower figure could still end at the later time and hide the rise.
    reader.until_label("example-two").await;
    let answer = reader.board.get("/api/usage").await.json();
    assert_eq!(answer["accounts"][0].get("active"), None);

    clock.move_to("2030-01-01T04:05:00Z");
    let read_at = || reader.usage().last.map(|(_, taken_at)| taken_at);
    until(|| read_at() == Some(clock.time()), "a later reading").await;

    let answer = reader.board.get("/api/usage").await.json();
    assert_eq!(answer["state"], "ok");
    assert_eq!(answer["accounts"][0]["active"], true);
    assert_eq!(answer["accounts"][0]["roseSecondsAgo"], 1);
}

#[tokio::test]
async fn a_reading_is_stale_for_a_run_under_way_while_one_is_waited_for() {
    let manager = UserManager::new();
    let clock = Clock::new();
    let reading_clock = clock.clone();
    let settings = UsageRunSettings {
        clock: Arc::new(move || reading_clock.time()),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), SHORT, settings);
    reader.until_label("example-one").await;
    manager.holds(&accounts("example-two"));
    until(|| !manager.processes("held-runs").is_empty(), "a held run").await;

    clock.move_to("2030-01-01T04:10:00Z");
    let answer = reader.board.get("/api/usage").await.json();

    assert_eq!(answer["state"], "stale");
    assert_eq!(answer["reason"], "run_under_way");
}

#[tokio::test]
async fn the_usage_is_read_at_start_and_again_every_interval() {
    let manager = UserManager::new();
    let reader = Reader::start(&manager, SHORT);
    reader.until_label("example-one").await;
    let kept = reader.usage();
    assert_eq!(kept.started_at, Some(now()));
    assert_eq!(kept.last.map(|(_, taken_at)| taken_at), Some(now()));

    manager.answers(&accounts("example-two"));

    reader.until_label("example-two").await;
    assert_eq!(reader.failure(), None);
}

#[tokio::test]
async fn a_slow_run_is_waited_for_and_no_other_one_starts_meanwhile() {
    let manager = UserManager::new();
    manager.holds(&accounts("late"));
    let reader = Reader::start(&manager, SHORT);
    until(|| !manager.runs().is_empty(), "the run").await;

    tokio::time::sleep(6 * SHORT).await;

    assert_eq!(manager.clients().len(), 1);
    assert!(is_running(manager.runs()[0]));
    assert_eq!(reader.usage().last, None);
    manager.release();
    reader.until_label("late").await;
    assert_eq!(reader.failure(), None);
}

#[tokio::test]
async fn a_run_of_an_earlier_server_is_no_failure_and_the_next_tick_reads() {
    capture_logs();
    let manager = UserManager::new();
    manager.holds(&accounts("example-one"));
    let earlier = Reader::start(&manager, ENDLESS);
    until(|| !manager.runs().is_empty(), "the run").await;
    earlier.stop().await;

    let reader = Reader::start(&manager, SHORT);
    until(
        || manager.processes("refused").len() >= 3,
        "refused starts at the usual interval",
    )
    .await;

    assert_eq!(manager.runs().len(), 1);
    assert_eq!(reader.failure(), None);
    assert_eq!(reader.usage().last, None);
    let question = fs::read_to_string(manager.path("question")).expect("a question");
    assert_eq!(
        question,
        "--user\nshow\nagent-board-usage.service\n-p\nLoadState,ActiveState,SubState,MainPID\n"
    );
    // Not after the release: a run that ends between a refusal and the question is a failure.
    assert!(!logged().contains("cannot read the usage"), "{}", logged());
    manager.release();
    reader.until_label("example-one").await;
}

#[tokio::test]
async fn a_stopping_server_leaves_the_run_and_its_client_alone() {
    let manager = UserManager::new();
    manager.holds(&accounts("example-one"));
    let reader = Reader::start(&manager, ENDLESS);
    until(|| !manager.runs().is_empty(), "the run").await;
    let (client, run) = (manager.clients()[0], manager.runs()[0]);

    reader.stop().await;

    assert!(is_running(client));
    assert!(is_running(run));
    let client_id = Pid::from_raw(client).expect("a process id");
    kill_process(client_id, Signal::TERM).expect("the client ends");
    until(|| !is_running(client), "the client to end").await;
    assert!(is_running(run));
}

#[test]
fn a_run_can_write_to_standard_error_once_its_server_is_gone() {
    let manager = UserManager::new();
    manager.holds_script("echo late >&2 && : >wrote");
    // Only the end of its runtime closes what a server holds of a run.
    let server = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    server.block_on(async {
        let reader = Reader::start(&manager, ENDLESS);
        until(|| !manager.runs().is_empty(), "the run").await;
        reader.stop().await;
    });
    drop(server);
    assert!(is_running(manager.runs()[0]));

    manager.release();

    assert!(manager.wait_for_stand_ins(), "the run did not end");
    assert!(
        manager.path("wrote").exists(),
        "the run did not get past its write to standard error"
    );
}

#[tokio::test]
async fn a_run_without_a_usable_answer_fails_with_its_reason() {
    let too_much = format!(
        "head -c 1000001 /dev/zero | tr '\\0' ' '\nprintf '%s' '{}'",
        accounts("example-one")
    );
    for (script, reason) in [
        ("exit 0", "no_answer"),
        ("exit 1", "no_answer"),
        ("printf 'no JSON'", "unreadable_answer"),
        (
            r#"printf '%s' '{"schemaVersion": 1, "error": {"message": "x"}}'; exit 1"#,
            "tool_error",
        ),
        (
            r#"printf '%s' '{"schemaVersion": 2, "accounts": []}'"#,
            "unsupported_version",
        ),
        (&too_much, "too_much_output"),
    ] {
        let manager = UserManager::new();
        manager.runs_script(script);
        let reader = Reader::start(&manager, ENDLESS);
        reader.until_failure(reason).await;
        assert_eq!(reader.usage().last, None, "{reason}");
        assert_eq!(manager.runs().len(), 1, "{reason}");
    }
}

#[tokio::test]
async fn an_answer_counts_whatever_the_exit_code_and_however_much_is_said_beside_it() {
    let manager = UserManager::new();
    manager.runs_script(&format!(
        "head -c 300000 /dev/zero >&2\nprintf '%s' '{}'\nexit 1",
        accounts("example-one")
    ));
    let reader = Reader::start(&manager, ENDLESS);
    reader.until_label("example-one").await;
    assert_eq!(reader.failure(), None);
}

#[tokio::test]
async fn a_missing_tool_starts_no_process() {
    let manager = UserManager::new();
    let missing = text(&manager.path("no-tool"));
    let plain_file = text(&manager.path("answer"));
    for command in [missing, plain_file, "cswap".to_owned()] {
        let reader = Reader::start_with(command, ENDLESS, manager.settings());
        reader.until_failure("tool_not_found").await;
    }
    assert_eq!(manager.clients(), Vec::<i32>::new());
}

#[tokio::test]
async fn a_missing_systemd_run_is_a_run_that_did_not_start() {
    let manager = UserManager::new();
    let settings = UsageRunSettings {
        systemd_run: text(&manager.path("no-systemd-run")),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), ENDLESS, settings);
    reader.until_failure("run_not_started").await;
    assert_eq!(manager.runs(), Vec::<i32>::new());
}

#[tokio::test]
async fn a_refusal_that_cannot_be_confirmed_is_a_failure() {
    let manager = UserManager::new();
    fs::create_dir(manager.path("units").join(UNIT)).expect("a living unit");
    fs::write(manager.path("manager-is-out"), "").expect("a manager that does not answer");
    let reader = Reader::start(&manager, ENDLESS);
    reader.until_failure("no_answer").await;
    assert_eq!(manager.runs(), Vec::<i32>::new());

    let settings = UsageRunSettings {
        systemctl: text(&manager.path("no-systemctl")),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), ENDLESS, settings);
    reader.until_failure("no_answer").await;
}

#[tokio::test]
async fn a_run_past_all_patience_is_given_up_but_not_ended() {
    let manager = UserManager::new();
    manager.holds(&accounts("example-one"));
    let settings = UsageRunSettings {
        patience: SHORT,
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), ENDLESS, settings);
    reader.until_failure("took_too_long").await;
    until(|| !manager.runs().is_empty(), "the run").await;
    assert!(is_running(manager.clients()[0]));
    assert!(is_running(manager.runs()[0]));
}

#[tokio::test]
async fn a_failure_keeps_the_earlier_reading_and_is_logged_once() {
    capture_logs();
    let manager = UserManager::new();
    let reader = Reader::start(&manager, SHORT);
    reader.until_label("example-one").await;

    manager.runs_script("exit 0");
    reader.until_failure("no_answer").await;
    let failed_runs = manager.runs().len();
    until(|| manager.runs().len() >= failed_runs + 2, "more failures").await;
    assert_eq!(reader.label().as_deref(), Some("example-one"));

    manager.answers(&accounts("example-two"));
    reader.until_label("example-two").await;
    assert_eq!(reader.failure(), None);

    let count = |text: &str| logged().matches(text).count();
    assert_eq!(count("cannot read the usage"), 1, "{}", logged());
    assert_eq!(
        count("cannot read the usage of the Claude subscriptions: no_answer"),
        1
    );
    assert_eq!(
        count("the usage of the Claude subscriptions can be read again"),
        1
    );
}

/// The names and the contents of all files below `directory`.
fn everything_in(directory: &Path) -> String {
    let mut found = String::new();
    for entry in fs::read_dir(directory).expect("a directory") {
        let path = entry.expect("an entry").path();
        found.push_str(&path.to_string_lossy());
        if path.is_dir() {
            found.push_str(&everything_in(&path));
        } else if path.is_file() {
            found.push_str(&String::from_utf8_lossy(&fs::read(&path).expect("a file")));
        }
    }
    found
}

/// Asserts that no response holds what a run said beside the reading, and that the board's holds
/// nothing of the reading either.
async fn assert_responses_hold_nothing_private(board: &Harness) {
    for route in ["/api/usage", "/api/waiting"] {
        let reply = board.get(route).await;
        let usage = reply.text();
        for private in [
            "marker-in-field",
            "marker-in-value",
            "marker-in-email",
            "marker-in-organisation",
            "marker-in-stdout",
            "marker-in-stderr",
            "marker-in-error",
            PATH_MARKER,
        ] {
            assert!(!usage.contains(private), "{private} in {usage}");
        }
    }
    let reply = board.get("/api/board").await;
    let whole = reply.text();
    for private in ["marker-in", "98.7654", "example-one", "2031-02-03"] {
        assert!(!whole.contains(private), "{private} in {whole}");
    }
}

#[tokio::test]
async fn nothing_a_run_says_reaches_the_log_a_file_or_a_response() {
    capture_logs();
    let manager = UserManager::new();
    let answer = json!({
        "schemaVersion": 1,
        "marker-in-field": "marker-in-value",
        "accounts": [{
            "number": 1,
            "email": "marker-in-email@example.invalid",
            "organizationName": "marker-in-organisation",
            "alias": "marker-in-alias",
            "usageStatus": "ok",
            "usage": {"fiveHour": {"pct": 98.7654, "resetsAt": "2031-02-03T04:05:06Z"}},
        }],
    });
    let with_stderr = |script: &str| format!("echo marker-in-stderr >&2\n{script}");
    manager.runs_script(&with_stderr(&format!("printf '%s' '{answer}'")));
    let reader = Reader::start(&manager, SHORT);
    reader.until_label("marker-in-alias").await;
    assert_responses_hold_nothing_private(&reader.board).await;

    manager.runs_script(&with_stderr("printf marker-in-stdout; exit 1"));
    reader.until_failure("unreadable_answer").await;
    assert_responses_hold_nothing_private(&reader.board).await;
    manager.runs_script(&with_stderr(
        r#"printf '%s' '{"error": {"message": "marker-in-error"}}'; exit 1"#,
    ));
    reader.until_failure("tool_error").await;
    assert_responses_hold_nothing_private(&reader.board).await;
    manager.answers(&accounts("example-one"));
    reader.until_label("example-one").await;

    let written = everything_in(reader.board.dir.path());
    let log = logged();
    assert!(log.contains("tool_error"), "{log}");
    for private in ["marker-in", "98.7654", "example-one", "2031-02-03"] {
        assert!(!log.contains(private), "{private} in {log}");
        assert!(!written.contains(private), "{private} in {written}");
    }
}
