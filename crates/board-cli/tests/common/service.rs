//! A `systemctl` that plays the board's systemd user service, as `sb` finds it on the host: it
//! starts the checkout's server in the background on `--user start` and stops it on `--user stop`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use tempfile::TempDir;

pub const TEST_SERVICE: &str = "board-test.service";

const SCRIPT: &str = "systemctl";
const CALLS: &str = "systemctl.log";
const PID_FILE: &str = "server.pid";
const FAIL_START: &str = "fail-start";
const START_NOTHING: &str = "start-nothing";

/// The stand-in and what it keeps: its calls, the pid of the server it started, and the switches
/// a test sets to make it fail.
pub(super) struct StandIn {
    tools: TempDir,
}

impl StandIn {
    /// A stand-in that starts the server of `checkout` with its log in `state`.
    pub(super) fn new(tools: TempDir, checkout: &Path, state: &Path) -> Self {
        let stand_in = Self { tools };
        let script = stand_in.script();
        fs::write(&script, script_text(stand_in.dir(), checkout, state)).expect("the stand-in");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))
            .expect("an executable stand-in");
        stand_in
    }

    pub(super) fn dir(&self) -> &Path {
        self.tools.path()
    }

    pub(super) fn script(&self) -> PathBuf {
        self.dir().join(SCRIPT)
    }

    pub(super) fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.dir().join(CALLS))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub(super) fn fail_start(&self, stderr: &str) {
        fs::write(self.dir().join(FAIL_START), stderr).expect("the failure switch");
    }

    pub(super) fn start_nothing(&self) {
        fs::write(self.dir().join(START_NOTHING), "").expect("the start-nothing switch");
    }

    /// Kills the server the stand-in started, if it still runs.
    pub(super) fn kill_server(&self) {
        if let Some(pid) = self
            .server_pid()
            .filter(|&pid| test_kill_process(pid).is_ok())
        {
            let _ = kill_process(pid, Signal::KILL);
        }
    }

    fn server_pid(&self) -> Option<Pid> {
        let text = fs::read_to_string(self.dir().join(PID_FILE)).ok()?;
        Pid::from_raw(text.trim().parse().ok()?)
    }
}

/// Only shell built-ins, so that the stand-in runs under any `PATH`. Job control (`set -m`) puts
/// the server into a process group of its own, as systemd does, so that killing the process
/// group of whoever started it leaves the server running.
fn script_text(tools: &Path, checkout: &Path, state: &Path) -> String {
    let tools = quoted(tools);
    let entry = quoted(&checkout.join("bin/session-board"));
    let log = quoted(&state.join("server.log"));
    format!(
        r#"#!/bin/sh
tools={tools}
pid_file="$tools/{PID_FILE}"
printf '%s\n' "$*" >> "$tools/{CALLS}"

running() {{
  pid=
  {{ read -r pid < "$pid_file"; }} 2>/dev/null
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null
}}

case "$*" in
  "--user start {TEST_SERVICE}")
    if [ -e "$tools/{FAIL_START}" ]; then
      while IFS= read -r line || [ -n "$line" ]; do
        printf '%s\n' "$line" >&2
      done < "$tools/{FAIL_START}"
      exit 1
    fi
    if [ -e "$tools/{START_NOTHING}" ] || running; then
      exit 0
    fi
    set -m
    {entry} serve < /dev/null >> {log} 2>&1 &
    printf '%s\n' "$!" > "$pid_file"
    exit 0
    ;;
  "--user stop {TEST_SERVICE}")
    if running; then
      kill -TERM "$pid"
    fi
    : > "$pid_file"
    exit 0
    ;;
esac
for unit; do :; done
printf 'Unit %s not found.\n' "$unit" >&2
exit 5
"#
    )
}

fn quoted(path: &Path) -> String {
    let text = path.to_str().expect("a UTF-8 path");
    format!("'{}'", text.replace('\'', r"'\''"))
}
