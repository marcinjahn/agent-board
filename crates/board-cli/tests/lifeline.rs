//! The `lifeline` and `ended` commands, run as the binary with a state directory of their own.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_core::lifeline::{ForRemoval, is_live, take_for_removal};
use rustix::fs::{FlockOperation, flock};
use tempfile::TempDir;

const USAGE: &str = "session-board: usage: session-board lifeline <session-id> <claude-pid>\n";

/// A state directory and a home directory, and the processes started in them, which are killed
/// when the test ends however it ends.
struct Env {
    state: TempDir,
    home: TempDir,
    children: Vec<Child>,
}

impl Env {
    fn new() -> Self {
        let env = Self {
            state: TempDir::new().expect("a state directory"),
            home: TempDir::new().expect("a home directory"),
            children: Vec::new(),
        };
        let temporary = std::env::temp_dir()
            .canonicalize()
            .expect("a temporary root");
        for directory in [&env.state, &env.home] {
            let directory = directory.path().canonicalize().expect("the directory");
            assert!(directory.starts_with(&temporary), "{}", directory.display());
        }
        env
    }

    fn lifeline_file(&self, sid: &str) -> PathBuf {
        self.state.path().join("lifelines").join(sid)
    }

    fn command(&self, state: &Path, args: &[&str]) -> Command {
        assert!(state.starts_with(self.state.path()), "{}", state.display());
        let mut command = Command::new(assert_cmd::cargo::cargo_bin!("session-board"));
        command
            .args(args)
            .env_clear()
            .env("HOME", self.home.path())
            .env("SESSION_BOARD_STATE", state)
            .env("SESSION_BOARD_PORT", "1")
            .env("SESSION_BOARD_RUNTIME_DIR", self.home.path().join("run"))
            .env(
                "SESSION_BOARD_PROJECTS_DIR",
                self.home.path().join("projects"),
            )
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(self.state.path(), args)
            .output()
            .expect("the binary runs")
    }

    fn spawn_lifeline(&mut self, sid: &str, pid: u32) -> usize {
        let child = self
            .command(self.state.path(), &["lifeline", sid, &pid.to_string()])
            .spawn()
            .expect("the binary runs");
        self.children.push(child);
        self.children.len() - 1
    }

    fn spawn_sleeper(&mut self) -> usize {
        let child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .spawn()
            .expect("sleep runs");
        self.children.push(child);
        self.children.len() - 1
    }

    fn pid(&self, child: usize) -> u32 {
        self.children[child].id()
    }

    fn kill_and_reap(&mut self, child: usize) {
        self.children[child].kill().expect("the child is killed");
        self.children[child].wait().expect("the child is reaped");
    }

    /// The exit status of a child, if it exits within `timeout`.
    fn wait_for_exit(&mut self, child: usize, timeout: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.children[child]
                .try_wait()
                .expect("the child is polled")
            {
                return Some(status);
            }
            if Instant::now() >= deadline {
                return None;
            }
            sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        sleep(Duration::from_millis(20));
    }
}

fn has_open(pid: u32, path: &Path) -> bool {
    let path = path.canonicalize().expect("the file");
    fs::read_dir(format!("/proc/{pid}/fd")).is_ok_and(|descriptors| {
        descriptors
            .flatten()
            .any(|descriptor| fs::read_link(descriptor.path()).is_ok_and(|open| open == path))
    })
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn lifeline_is_held(path: &Path) -> bool {
    is_live(path).expect("the lifeline is probed")
}

#[test]
fn a_lifeline_holds_its_lock_until_the_process_is_gone() {
    let mut env = Env::new();
    let claude = env.spawn_sleeper();
    let lifeline = env.spawn_lifeline("s1", env.pid(claude));
    let file = env.lifeline_file("s1");

    assert!(
        wait_until(Duration::from_secs(1), || lifeline_is_held(&file)),
        "the lifeline is held"
    );
    assert!(
        env.wait_for_exit(lifeline, Duration::from_millis(300))
            .is_none()
    );

    env.kill_and_reap(claude);
    let status = env.wait_for_exit(lifeline, Duration::from_secs(4));

    assert!(status.is_some_and(|status| status.success()));
    assert!(!file.exists());
}

#[test]
fn a_removed_lifeline_ends_without_removing_anything_else() {
    let mut env = Env::new();
    let claude = env.spawn_sleeper();
    let lifeline = env.spawn_lifeline("s1", env.pid(claude));
    let file = env.lifeline_file("s1");
    assert!(wait_until(Duration::from_secs(1), || lifeline_is_held(
        &file
    )));
    let other = env.lifeline_file("s2");
    File::create(&other).expect("another lifeline");

    fs::remove_file(&file).expect("the lifeline is removed");
    let status = env.wait_for_exit(lifeline, Duration::from_secs(4));

    assert!(status.is_some_and(|status| status.success()));
    assert!(other.exists());
    assert!(!file.exists());
}

#[test]
fn a_replaced_lifeline_ends_and_leaves_its_replacement() {
    let mut env = Env::new();
    let claude = env.spawn_sleeper();
    let lifeline = env.spawn_lifeline("s1", env.pid(claude));
    let file = env.lifeline_file("s1");
    assert!(wait_until(Duration::from_secs(1), || lifeline_is_held(
        &file
    )));

    fs::remove_file(&file).expect("the lifeline is removed");
    fs::write(&file, "new").expect("a new lifeline");
    let status = env.wait_for_exit(lifeline, Duration::from_secs(4));

    assert!(status.is_some_and(|status| status.success()));
    assert_eq!(fs::read_to_string(&file).expect("the replacement"), "new");
}

#[test]
fn a_lifeline_whose_file_is_removed_before_it_gets_the_lock_holds_a_new_one() {
    let mut env = Env::new();
    fs::create_dir(env.state.path().join("lifelines")).expect("the lifelines directory");
    let file = env.lifeline_file("s1");
    File::create(&file).expect("the lifeline of the session before");
    let ForRemoval::Taken(remover) = take_for_removal(&file).expect("the lifeline is taken") else {
        panic!("nothing holds the lifeline");
    };
    let claude = env.spawn_sleeper();
    let lifeline = env.spawn_lifeline("s1", env.pid(claude));
    assert!(wait_until(Duration::from_secs(2), || has_open(
        env.pid(lifeline),
        &file
    )));

    remover.remove().expect("the lifeline is removed");

    assert!(
        wait_until(Duration::from_secs(2), || lifeline_is_held(&file)),
        "the lifeline at the path is held"
    );
    assert!(
        env.wait_for_exit(lifeline, Duration::from_millis(300))
            .is_none()
    );

    fs::remove_file(&file).expect("the lifeline is removed");
    let status = env.wait_for_exit(lifeline, Duration::from_secs(4));
    assert!(status.is_some_and(|status| status.success()));
    assert!(!file.exists());
}

#[test]
fn a_lifeline_does_not_bring_back_a_removed_state_directory() {
    let env = Env::new();
    let state = env.state.path().join("gone/state");

    let output = env
        .command(&state, &["lifeline", "s1", &std::process::id().to_string()])
        .output()
        .expect("the binary runs");

    assert!(output.status.success());
    assert_eq!(output.stdout, b"");
    assert_eq!(stderr(&output), "");
    assert!(!env.state.path().join("gone").exists());
}

#[test]
fn a_lifeline_creates_the_lifelines_directory_in_an_existing_state_directory() {
    let mut env = Env::new();
    let claude = env.spawn_sleeper();
    let lifeline = env.spawn_lifeline("s1", env.pid(claude));

    assert!(wait_until(Duration::from_secs(1), || lifeline_is_held(
        &env.lifeline_file("s1")
    )));
    env.kill_and_reap(claude);
    assert!(
        env.wait_for_exit(lifeline, Duration::from_secs(4))
            .is_some()
    );
}

#[test]
fn a_second_lifeline_gives_up_after_waiting_for_the_lock() {
    let mut env = Env::new();
    let claude = env.spawn_sleeper();
    let first = env.spawn_lifeline("s1", env.pid(claude));
    let file = env.lifeline_file("s1");
    assert!(wait_until(Duration::from_secs(1), || lifeline_is_held(
        &file
    )));

    let started = Instant::now();
    let second = env.spawn_lifeline("s1", env.pid(claude));
    let status = env.wait_for_exit(second, Duration::from_secs(10));
    let waited = started.elapsed();

    assert!(status.is_some_and(|status| status.success()));
    assert!(waited >= Duration::from_millis(4500), "{waited:?}");
    assert!(waited < Duration::from_secs(7), "{waited:?}");
    assert!(
        env.wait_for_exit(first, Duration::from_millis(100))
            .is_none()
    );
    assert!(lifeline_is_held(&file));
}

#[test]
fn a_lock_held_by_another_open_file_description_is_waited_for_and_respected() {
    let mut env = Env::new();
    fs::create_dir(env.state.path().join("lifelines")).expect("the lifelines directory");
    let file = env.lifeline_file("s1");
    let holder = File::create(&file).expect("the lifeline");
    flock(&holder, FlockOperation::NonBlockingLockExclusive).expect("the lock");

    let started = Instant::now();
    let lifeline = env.spawn_lifeline("s1", std::process::id());
    let status = env.wait_for_exit(lifeline, Duration::from_secs(10));
    let waited = started.elapsed();

    assert!(status.is_some_and(|status| status.success()));
    assert!(waited >= Duration::from_millis(4500), "{waited:?}");
    assert!(waited < Duration::from_secs(7), "{waited:?}");
    assert!(file.exists());
    assert!(lifeline_is_held(&file));
}

#[test]
fn a_lifeline_whose_process_is_gone_ends_at_once_and_removes_its_file() {
    let mut env = Env::new();
    let claude = env.spawn_sleeper();
    let pid = env.pid(claude);
    env.kill_and_reap(claude);

    let lifeline = env.spawn_lifeline("s1", pid);
    let status = env.wait_for_exit(lifeline, Duration::from_secs(1));

    assert!(status.is_some_and(|status| status.success()));
    assert!(!env.lifeline_file("s1").exists());
}

#[test]
fn a_pid_too_big_for_a_process_is_a_process_that_is_gone() {
    let env = Env::new();

    let output = env.run(&["lifeline", "s1", "99999999999999999999"]);

    assert!(output.status.success());
    assert!(!env.lifeline_file("s1").exists());
}

#[test]
fn a_lifeline_with_wrong_arguments_is_a_usage_error() {
    let env = Env::new();
    for args in [
        &["lifeline"][..],
        &["lifeline", "s1"],
        &["lifeline", "", "1"],
        &["lifeline", "s1", ""],
        &["lifeline", "a/b", "1"],
        &["lifeline", ".s", "1"],
        &["lifeline", "s1", "12a"],
        &["lifeline", "s1", "-1"],
        &["lifeline", "s1", " 1"],
    ] {
        let output = env.run(args);

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(stderr(&output), USAGE, "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
    assert!(!env.state.path().join("lifelines").exists());
}

fn run_ended(env: &Env, input: &str) -> Output {
    let mut child = env
        .command(env.state.path(), &["ended"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("the binary runs");
    child
        .stdin
        .take()
        .expect("a pipe")
        .write_all(input.as_bytes())
        .expect("the input is written");
    child.wait_with_output().expect("the binary ends")
}

fn lifeline_in(env: &Env, sid: &str) -> PathBuf {
    let file = env.lifeline_file(sid);
    fs::create_dir_all(file.parent().expect("a directory")).expect("the lifelines directory");
    File::create(&file).expect("a lifeline");
    file
}

#[test]
fn ended_removes_the_lifeline_of_the_session() {
    let env = Env::new();
    let file = lifeline_in(&env, "s1");
    let other = lifeline_in(&env, "s2");

    let output = run_ended(&env, r#"{"session_id": "s1", "reason": "exit"}"#);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"");
    assert_eq!(stderr(&output), "");
    assert!(!file.exists());
    assert!(other.exists());
}

#[test]
fn ended_ends_a_running_lifeline() {
    let mut env = Env::new();
    let claude = env.spawn_sleeper();
    let lifeline = env.spawn_lifeline("s1", env.pid(claude));
    assert!(wait_until(Duration::from_secs(1), || lifeline_is_held(
        &env.lifeline_file("s1")
    )));

    assert!(run_ended(&env, r#"{"session_id": "s1"}"#).status.success());

    let status = env.wait_for_exit(lifeline, Duration::from_secs(4));
    assert!(status.is_some_and(|status| status.success()));
}

#[test]
fn ended_without_a_usable_session_id_removes_nothing() {
    let env = Env::new();
    let file = lifeline_in(&env, "s1");

    for input in [
        "{}",
        "",
        "null",
        r#"{"session_id": null}"#,
        r#"{"session_id": ""}"#,
        r#"{"session_id": "../s1"}"#,
        r#"{"session_id": "s3"}"#,
    ] {
        let output = run_ended(&env, input);

        assert_eq!(output.status.code(), Some(0), "{input}");
        assert!(output.stdout.is_empty(), "{input}");
    }
    assert!(file.exists());
}

#[test]
fn ended_fails_like_jq_on_input_that_is_not_an_object() {
    let env = Env::new();
    let file = lifeline_in(&env, "s1");

    for (input, code) in [("{", 2), ("nope", 2), ("[1]", 5), ("\"s1\"", 5)] {
        let output = run_ended(&env, input);

        assert_eq!(output.status.code(), Some(code), "{input}");
    }
    assert!(file.exists());
}

#[test]
fn ended_works_without_a_lifelines_directory() {
    let env = Env::new();

    let output = run_ended(&env, r#"{"session_id": "s1"}"#);

    assert_eq!(output.status.code(), Some(0));
    assert!(!env.state.path().join("lifelines").exists());
}
