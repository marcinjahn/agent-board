//! `sb watch`, as a session runs it in the background.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, ExitStatus, Stdio};
use std::thread::{self, JoinHandle, sleep};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, kill_process_group};

use super::{Board, IDLE, Output, POLL, REPORT_TIMEOUT, wait_until};

/// A `session-board watch` in a process group of its own, which is killed with everything it
/// started when dropped, as the end of its session does.
pub struct Watcher {
    child: Child,
    /// The output, read as it comes so that a watcher is never stuck on a full pipe.
    stdout: Option<JoinHandle<Vec<u8>>>,
    stderr: Option<JoinHandle<Vec<u8>>>,
    ended: Option<Output>,
}

impl Watcher {
    fn start(board: &Board, sid: &str, extra_env: &[(&str, &str)]) -> Self {
        let mut child = board
            .command(&["watch", sid])
            .envs(extra_env.iter().copied())
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the watcher starts");
        let stdout = collect(child.stdout.take().expect("a piped stdout"));
        let stderr = collect(child.stderr.take().expect("a piped stderr"));
        Self {
            child,
            stdout: Some(stdout),
            stderr: Some(stderr),
            ended: None,
        }
    }

    /// What the watcher left once it ended, or `None` if it is still watching after `timeout`.
    pub fn result(&mut self, timeout: Duration) -> Option<Output> {
        if self.ended.is_none() {
            let status = self.wait(timeout)?;
            self.ended = Some(Output {
                code: status.code(),
                stdout: text(self.stdout.take()),
                stderr: text(self.stderr.take()),
            });
        }
        self.ended.clone()
    }

    pub fn running(&mut self) -> bool {
        self.child
            .try_wait()
            .expect("the watcher's status")
            .is_none()
    }

    /// Ends the watcher with SIGTERM, as the user does, and waits for it.
    pub fn stop(&mut self) {
        if self.running() {
            kill_process(Pid::from_child(&self.child), Signal::TERM).expect("the signal is sent");
        }
        assert!(
            self.result(REPORT_TIMEOUT).is_some(),
            "the watcher did not end"
        );
    }

    /// Kills the watcher with the request it holds, as the end of its session does.
    pub fn kill(&mut self) {
        if self.running() {
            let _ = kill_process_group(Pid::from_child(&self.child), Signal::KILL);
        }
        let _ = self.child.wait();
    }

    fn wait(&mut self, timeout: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait().expect("the watcher's status") {
                return Some(status);
            }
            if Instant::now() >= deadline {
                return None;
            }
            sleep(POLL);
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.kill();
    }
}

fn collect(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

fn text(reader: Option<JoinHandle<Vec<u8>>>) -> String {
    let bytes = reader
        .expect("the output is collected once")
        .join()
        .expect("the output is read");
    String::from_utf8(bytes).expect("UTF-8 output")
}

impl Board {
    pub fn start_watcher(&self, sid: &str) -> Watcher {
        self.start_watcher_with(sid, &[])
    }

    /// A watcher with `extra_env` on top of the board's environment.
    pub fn start_watcher_with(&self, sid: &str, extra_env: &[(&str, &str)]) -> Watcher {
        Watcher::start(self, sid, extra_env)
    }

    /// Runs a watcher until it ends; `None` if it was still watching after `timeout`.
    pub fn watch(&self, sid: &str, timeout: Duration) -> Option<Output> {
        let mut watcher = self.start_watcher(sid);
        let result = watcher.result(timeout);
        if result.is_none() {
            watcher.stop();
        }
        result
    }

    pub fn assert_reports(&self, sid: &str, lines: &[&str]) {
        let output = self
            .watch(sid, REPORT_TIMEOUT)
            .unwrap_or_else(|| panic!("the watcher did not report {lines:?}"));
        assert!(output.success(), "{}", output.stderr);
        let mut reported: Vec<_> = output.stdout.lines().collect();
        reported.sort_unstable();
        let mut expected = lines.to_vec();
        expected.sort_unstable();
        assert_eq!(reported, expected, "stderr: {}", output.stderr);
    }

    pub fn assert_keeps_watching(&self, sid: &str) {
        assert_eq!(
            self.watch(sid, IDLE),
            None,
            "the watcher ended although there was nothing to report"
        );
    }

    /// A watcher whose request the server holds open.
    pub fn start_listening_watcher(&self, sid: &str) -> Watcher {
        self.start_listening_watcher_with(sid, &[])
    }

    /// A listening watcher with `extra_env` on top of the board's environment.
    pub fn start_listening_watcher_with(&self, sid: &str, extra_env: &[(&str, &str)]) -> Watcher {
        let watcher = self.start_watcher_with(sid, extra_env);
        assert!(
            wait_until(REPORT_TIMEOUT, || {
                self.on_page(sid)
                    .is_some_and(|session| session["listening"] == true)
            }),
            "the watcher did not connect"
        );
        watcher
    }
}
