//! The `umbriel` window manager's command line.
//!
//! Every `--json` call prints either the value itself or an `{"ok": value}` envelope; both are
//! read as the value.

use std::ffi::{OsStr, OsString};
use std::io;
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use serde_json::Value;

use crate::process::{self, RunError};

#[derive(Debug, thiserror::Error)]
pub enum UmbrielError {
    #[error("cannot run `{command}`: {source}")]
    Spawn {
        command: String,
        #[source]
        source: io::Error,
    },
    /// `detail` is umbriel's own message, empty when it gave none.
    #[error("`{command}` failed: {status}{}", detail_suffix(.detail))]
    Failed {
        command: String,
        status: ExitStatus,
        detail: String,
    },
    #[error("`{command}` did not answer in time")]
    TimedOut { command: String },
    #[error("`{command}` did not print JSON: {source}")]
    InvalidJson {
        command: String,
        #[source]
        source: serde_json::Error,
    },
}

/// What umbriel says when no window has the keyboard.
const NO_FOCUSED_WINDOW: &str = "no focused window";

fn detail_suffix(detail: &str) -> String {
    if detail.is_empty() {
        String::new()
    } else {
        format!(": {detail}")
    }
}

/// A client of the `umbriel` program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Umbriel {
    program: OsString,
    mode: Mode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    /// Runs in the caller's own environment, without a deadline.
    Inherited,
    /// Runs in exactly `environment`, within `deadline`, and treats an `err` reply as a failure.
    Isolated {
        environment: Vec<(OsString, OsString)>,
        deadline: Duration,
    },
}

impl Default for Umbriel {
    /// The `umbriel` found on `PATH`.
    fn default() -> Self {
        Self::new("umbriel")
    }
}

impl Umbriel {
    #[must_use]
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            mode: Mode::Inherited,
        }
    }

    /// A client whose every request runs in exactly `environment`, nothing of the caller's own,
    /// and is given up on after `deadline`. Its failures carry umbriel's own message.
    #[must_use]
    pub fn in_environment(
        program: impl Into<OsString>,
        environment: impl IntoIterator<Item = (OsString, OsString)>,
        deadline: Duration,
    ) -> Self {
        Self {
            program: program.into(),
            mode: Mode::Isolated {
                environment: environment.into_iter().collect(),
                deadline,
            },
        }
    }

    /// # Errors
    ///
    /// Returns [`UmbrielError`] when `umbriel workspaces --json` fails or prints no JSON.
    pub fn workspaces(&self) -> Result<Value, UmbrielError> {
        self.json("workspaces")
    }

    /// The id of the window that has the keyboard, rendered the way `jq -r` renders it.
    ///
    /// `None` when there is none or when umbriel cannot tell.
    #[must_use]
    pub fn focused_window_id(&self) -> Option<String> {
        let stdout = self
            .run(
                &["focused-window", "--json"].map(OsString::from),
                Stdio::null(),
            )
            .ok()?;
        window_id(&payload(serde_json::from_slice(&stdout).ok()?))
    }

    /// The id of the window that has the keyboard, rendered the way `jq -r` renders it; `None`
    /// when there is none.
    ///
    /// # Errors
    ///
    /// Returns [`UmbrielError`] when `umbriel focused-window --json` fails for any other reason
    /// than there being no focused window, or prints no JSON.
    pub fn focused_window(&self) -> Result<Option<String>, UmbrielError> {
        let args = ["focused-window", "--json"].map(OsString::from);
        let stdout = match self.run(&args, Stdio::piped()) {
            Ok(stdout) => stdout,
            Err(UmbrielError::Failed { detail, .. }) if detail.contains(NO_FOCUSED_WINDOW) => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let reply =
            serde_json::from_slice(&stdout).map_err(|source| UmbrielError::InvalidJson {
                command: self.describe(&args),
                source,
            })?;
        Ok(window_id(&payload(reply)))
    }

    /// # Errors
    ///
    /// Returns [`UmbrielError`] when `umbriel windows --json` fails or prints no JSON.
    pub fn windows(&self) -> Result<Value, UmbrielError> {
        self.json("windows")
    }

    /// # Errors
    ///
    /// Returns [`UmbrielError`] when `umbriel outputs --json` fails or prints no JSON.
    pub fn outputs(&self) -> Result<Value, UmbrielError> {
        self.json("outputs")
    }

    /// The value of a config key, without its trailing newline.
    ///
    /// # Errors
    ///
    /// Returns [`UmbrielError`] when `umbriel config get` fails.
    pub fn config_get(&self, key: &str) -> Result<String, UmbrielError> {
        let stdout = self.run(
            &["config", "get", key].map(OsString::from),
            Stdio::inherit(),
        )?;
        Ok(String::from_utf8_lossy(&stdout)
            .trim_end_matches('\n')
            .to_owned())
    }

    /// Sends a message to the window manager, such as `window-focus <id>`.
    ///
    /// # Errors
    ///
    /// Returns [`UmbrielError`] when `umbriel msg` fails.
    pub fn msg<I, S>(&self, args: I) -> Result<(), UmbrielError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<OsString> = std::iter::once(OsString::from("msg"))
            .chain(args.into_iter().map(|arg| arg.as_ref().to_owned()))
            .collect();
        self.run(&args, Stdio::inherit()).map(drop)
    }

    fn json(&self, subcommand: &str) -> Result<Value, UmbrielError> {
        let args = [subcommand, "--json"].map(OsString::from);
        let stdout = self.run(&args, Stdio::inherit())?;
        serde_json::from_slice(&stdout)
            .map(payload)
            .map_err(|source| UmbrielError::InvalidJson {
                command: self.describe(&args),
                source,
            })
    }

    /// `stderr` is where an inheriting client sends umbriel's error output; a piped one has it
    /// captured, and an isolated client always captures it.
    fn run(&self, args: &[OsString], stderr: Stdio) -> Result<Vec<u8>, UmbrielError> {
        let mut command = Command::new(&self.program);
        command.args(args);
        let (status, stdout, stderr) = match &self.mode {
            Mode::Inherited => {
                let output = command
                    .stdin(Stdio::null())
                    .stderr(stderr)
                    .output()
                    .map_err(|source| UmbrielError::Spawn {
                        command: self.describe(args),
                        source,
                    })?;
                (output.status, output.stdout, output.stderr)
            }
            Mode::Isolated {
                environment,
                deadline,
            } => {
                command.env_clear().envs(environment.iter().cloned());
                let finished = process::run(command, *deadline).map_err(|error| match error {
                    RunError::Spawn(source) | RunError::Io(source) => UmbrielError::Spawn {
                        command: self.describe(args),
                        source,
                    },
                    RunError::TimedOut => UmbrielError::TimedOut {
                        command: self.describe(args),
                    },
                })?;
                (finished.status, finished.stdout, finished.stderr)
            }
        };
        let message = error_message(&stdout);
        // Only a client that is given an environment of its own takes an `err` reply for a failure
        // whatever the exit status; the inheriting one keeps judging by the status alone.
        let replied_with_error = matches!(self.mode, Mode::Isolated { .. }) && message.is_some();
        if status.success() && !replied_with_error {
            return Ok(stdout);
        }
        Err(UmbrielError::Failed {
            command: self.describe(args),
            status,
            detail: message.unwrap_or_else(|| String::from_utf8_lossy(&stderr).trim().to_owned()),
        })
    }

    fn describe(&self, args: &[OsString]) -> String {
        std::iter::once(&self.program)
            .chain(args)
            .map(|word| word.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What umbriel says went wrong in an `{"err": message}` reply.
fn error_message(stdout: &[u8]) -> Option<String> {
    let Value::Object(reply) = serde_json::from_slice(stdout).ok()? else {
        return None;
    };
    reply.get("err").map(jq_text)
}

/// The id in a `focused-window` reply, `None` when there is no window.
fn window_id(reply: &Value) -> Option<String> {
    let id = reply
        .get("id")
        .filter(|id| !matches!(id, Value::Null | Value::Bool(false)))?;
    Some(jq_text(id).trim_end_matches('\n').to_owned())
}

/// The value of an `{"ok": value}` envelope, or else the value itself.
#[must_use]
pub fn payload(value: Value) -> Value {
    match value {
        Value::Object(mut object) => object.remove("ok").unwrap_or(Value::Object(object)),
        other => other,
    }
}

/// The text `jq -r` prints for a value: a string raw, anything else as compact JSON.
#[must_use]
pub fn jq_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::expect_used,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    clippy::return_self_not_must_use,
    reason = "a stand-in for tests, which panics when it cannot be set up"
)]
pub mod test_support {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use tempfile::TempDir;

    use super::Umbriel;

    /// What umbriel 1.1.0 answered, recorded with both monitors powered off by idle: a laptop
    /// panel and an external display, the user's two windows, and the window a `spawn` then
    /// opened, which is on no workspace and no output. No entry holds a window title.
    pub mod powered_off {
        /// The whole reply of `umbriel outputs --json`.
        pub const OUTPUTS: &str = include_str!("../fixtures/powered-off/outputs.json");
        /// The `workspaces` of `umbriel workspaces --json`, before anything was sent.
        pub const WORKSPACES: &str = include_str!("../fixtures/powered-off/workspaces.json");
        /// The `windows` of `umbriel windows --json`, before anything was sent: the user's two.
        pub const WINDOWS: &str = include_str!("../fixtures/powered-off/windows.json");
        /// The `windows` of `umbriel windows --json` after a `spawn`: the user's two and the
        /// spawned program's, which [`WAITING_PID`] runs as.
        pub const WINDOWS_WITH_WAITING: &str =
            include_str!("../fixtures/powered-off/windows-with-waiting.json");
        /// The pid of the spawned program's window in [`WINDOWS_WITH_WAITING`].
        pub const WAITING_PID: u32 = 2_605_615;

        /// What umbriel prints on standard error when a request names an output that is powered
        /// off.
        pub fn unknown_output(output: &str) -> String {
            format!("error: unknown output: {output}")
        }
    }

    /// A `umbriel` stand-in: a shell script that prints the canned reply of its subcommand, or
    /// fails when told to, and records every call.
    pub struct StubUmbriel {
        dir: TempDir,
    }

    impl Default for StubUmbriel {
        fn default() -> Self {
            Self::new()
        }
    }

    impl StubUmbriel {
        pub fn new() -> Self {
            let dir = TempDir::new().expect("temp dir is created");
            let script = dir.path().join("umbriel");
            fs::write(
                &script,
                "#!/bin/sh\n\
                 dir=$(dirname \"$0\")\n\
                 printf '%s\\n' \"$*\" >>\"$dir/calls\"\n\
                 for word in \"$@\"; do printf '[%s]' \"$word\"; done >>\"$dir/words\"\n\
                 printf '\\n' >>\"$dir/words\"\n\
                 [ -f \"$dir/$1.fail\" ] && exit 3\n\
                 if [ -f \"$dir/$1.later\" ] && [ -f \"$dir/$1.asked\" ]; then\n\
                 cat \"$dir/$1.later\"\n\
                 elif [ -f \"$dir/$1.out\" ]; then\n\
                 cat \"$dir/$1.out\"\n\
                 fi\n\
                 touch \"$dir/$1.asked\"\n\
                 exit 0\n",
            )
            .expect("stub is written");
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755))
                .expect("stub is made executable");
            Self { dir }
        }

        /// Makes `umbriel <subcommand> ...` print `stdout`.
        pub fn reply(self, subcommand: &str, stdout: &str) -> Self {
            fs::write(self.dir.path().join(format!("{subcommand}.out")), stdout)
                .expect("reply is written");
            self
        }

        /// Makes every `umbriel <subcommand> ...` after the first print `stdout` instead.
        pub fn reply_after_first(self, subcommand: &str, stdout: &str) -> Self {
            fs::write(self.dir.path().join(format!("{subcommand}.later")), stdout)
                .expect("reply is written");
            self
        }

        /// Makes `umbriel <subcommand> ...` exit with a failure.
        pub fn failing(self, subcommand: &str) -> Self {
            fs::write(self.dir.path().join(format!("{subcommand}.fail")), "")
                .expect("failure is written");
            self
        }

        /// The stand-in's path.
        pub fn program(&self) -> PathBuf {
            self.dir.path().join("umbriel")
        }

        pub fn client(&self) -> Umbriel {
            Umbriel::new(self.program())
        }

        /// A client that runs the stand-in in an environment of its own: the test's `PATH`, which
        /// the script needs, and nothing else.
        pub fn isolated_client(&self, deadline: Duration) -> Umbriel {
            let path = std::env::var_os("PATH").expect("PATH is set");
            Umbriel::in_environment(self.program(), [(OsString::from("PATH"), path)], deadline)
        }

        /// The arguments of every call so far, one line each.
        pub fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.dir.path().join("calls"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }

        /// The arguments of every call so far, one line each, every argument in brackets, so
        /// that an argument holding spaces shows as one: `[msg][spawn][alacritty -e x]`.
        pub fn words(&self) -> Vec<String> {
            fs::read_to_string(self.dir.path().join("words"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use serde_json::json;
    use tempfile::TempDir;

    use super::test_support::StubUmbriel;
    use super::*;

    /// A `umbriel` whose whole behaviour is `body`, a shell script.
    fn script(body: &str) -> (TempDir, PathBuf) {
        let dir = TempDir::new().expect("temp dir is created");
        let path = dir.path().join("umbriel");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("script is written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("script is made executable");
        (dir, path)
    }

    /// The environment a script that runs `env -0 >env` next to itself saw.
    fn recorded_environment(dir: &Path) -> BTreeMap<OsString, OsString> {
        let raw = fs::read(dir.join("env")).expect("environment is recorded");
        raw.split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .filter_map(|entry| {
                let at = entry.iter().position(|byte| *byte == b'=')?;
                Some((
                    OsStr::from_bytes(&entry[..at]).to_owned(),
                    OsStr::from_bytes(&entry[at + 1..]).to_owned(),
                ))
            })
            .collect()
    }

    /// What `/bin/sh` sets or changes by itself.
    const SHELL_VARIABLES: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

    #[test]
    fn a_plain_value_is_returned_as_it_is() {
        let stub = StubUmbriel::new().reply("workspaces", r#"[{"id": 1, "focused": true}]"#);

        assert_eq!(
            stub.client().workspaces().expect("call succeeds"),
            json!([{"id": 1, "focused": true}])
        );
        assert_eq!(stub.calls(), ["workspaces --json"]);
    }

    #[test]
    fn the_ok_envelope_is_unwrapped() {
        let stub = StubUmbriel::new()
            .reply("windows", r#"{"ok": [{"id": "w1"}]}"#)
            .reply("outputs", r#"{"ok": null}"#);

        let umbriel = stub.client();

        assert_eq!(
            umbriel.windows().expect("call succeeds"),
            json!([{"id": "w1"}])
        );
        assert_eq!(umbriel.outputs().expect("call succeeds"), Value::Null);
    }

    #[test]
    fn an_object_without_ok_is_not_an_envelope() {
        let stub = StubUmbriel::new().reply("outputs", r#"{"error": "no", "okay": 1}"#);

        assert_eq!(
            stub.client().outputs().expect("call succeeds"),
            json!({"error": "no", "okay": 1})
        );
    }

    #[test]
    fn a_failing_call_is_an_error() {
        let stub = StubUmbriel::new()
            .reply("windows", "[]")
            .failing("workspaces")
            .failing("windows")
            .failing("outputs")
            .failing("config")
            .failing("msg");
        let umbriel = stub.client();

        assert!(matches!(
            umbriel.workspaces(),
            Err(UmbrielError::Failed { .. })
        ));
        assert!(matches!(
            umbriel.windows(),
            Err(UmbrielError::Failed { .. })
        ));
        assert!(matches!(
            umbriel.outputs(),
            Err(UmbrielError::Failed { .. })
        ));
        assert!(matches!(
            umbriel.config_get("layout.gap"),
            Err(UmbrielError::Failed { .. })
        ));
        assert!(matches!(
            umbriel.msg(["window-close", "w1"]),
            Err(UmbrielError::Failed { .. })
        ));
    }

    #[test]
    fn output_that_is_not_json_is_an_error() {
        let stub = StubUmbriel::new()
            .reply("windows", "not json")
            .reply("outputs", "");

        let umbriel = stub.client();

        assert!(matches!(
            umbriel.windows(),
            Err(UmbrielError::InvalidJson { .. })
        ));
        assert!(matches!(
            umbriel.outputs(),
            Err(UmbrielError::InvalidJson { .. })
        ));
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let umbriel = Umbriel::new("/nonexistent/umbriel");

        assert!(matches!(
            umbriel.workspaces(),
            Err(UmbrielError::Spawn { .. })
        ));
        assert_eq!(umbriel.focused_window_id(), None);
    }

    #[test]
    fn the_focused_window_id_is_rendered_as_jq_renders_it() {
        let cases = [
            (r#"{"id": "w7"}"#, Some("w7")),
            (r#"{"ok": {"id": "w7"}}"#, Some("w7")),
            (r#"{"id": 7}"#, Some("7")),
            (r#"{"id": true}"#, Some("true")),
            (r#"{"id": {"a": 1}}"#, Some(r#"{"a":1}"#)),
            (r#"{"id": "w7\n"}"#, Some("w7")),
            (r#"{"id": null}"#, None),
            (r#"{"id": false}"#, None),
            (r#"{"title": "no id"}"#, None),
            (r#"{"ok": null}"#, None),
            (r#"[{"id": 1}]"#, None),
            (r#""w7""#, None),
            ("", None),
            ("not json", None),
        ];

        for (stdout, expected) in cases {
            let stub = StubUmbriel::new().reply("focused-window", stdout);

            assert_eq!(
                stub.client().focused_window_id().as_deref(),
                expected,
                "for {stdout:?}"
            );
        }
    }

    #[test]
    fn no_focused_window_when_the_call_fails() {
        let stub = StubUmbriel::new()
            .reply("focused-window", r#"{"id": "w7"}"#)
            .failing("focused-window");

        assert_eq!(stub.client().focused_window_id(), None);
    }

    #[test]
    fn a_config_value_loses_its_trailing_newline() {
        let stub = StubUmbriel::new().reply("config", "8\n");

        assert_eq!(
            stub.client()
                .config_get("layout.gap")
                .expect("call succeeds"),
            "8"
        );
        assert_eq!(stub.calls(), ["config get layout.gap"]);
    }

    #[test]
    fn a_message_discards_its_output() {
        let stub = StubUmbriel::new().reply("msg", "noise\n");

        stub.client()
            .msg(["window-set-primary-extent", "0.6"])
            .expect("msg succeeds");

        assert_eq!(stub.calls(), ["msg window-set-primary-extent 0.6"]);
    }

    #[test]
    fn an_environment_client_passes_exactly_the_environment_it_was_given() {
        let (dir, path) = script("env -0 >\"$(dirname \"$0\")/env\"");
        let path_variable = std::env::var_os("PATH").expect("PATH is set");
        let umbriel = Umbriel::in_environment(
            path,
            [
                (OsString::from("PATH"), path_variable.clone()),
                (
                    OsString::from("WAYLAND_DISPLAY"),
                    OsString::from("wayland-9"),
                ),
            ],
            Duration::from_secs(10),
        );

        umbriel.msg(["window-focus", "w1"]).expect("msg succeeds");

        let mut seen = recorded_environment(dir.path());
        for name in SHELL_VARIABLES {
            seen.remove(OsStr::new(name));
        }
        assert_eq!(
            seen,
            BTreeMap::from([
                (OsString::from("PATH"), path_variable),
                (
                    OsString::from("WAYLAND_DISPLAY"),
                    OsString::from("wayland-9")
                ),
            ])
        );
    }

    #[test]
    fn a_client_without_an_environment_inherits_the_callers() {
        let (dir, path) = script("env -0 >\"$(dirname \"$0\")/env\"");

        Umbriel::new(path)
            .msg(["window-focus", "w1"])
            .expect("msg succeeds");

        let seen = recorded_environment(dir.path());
        let mut checked = 0;
        for (name, value) in std::env::vars_os() {
            if SHELL_VARIABLES
                .iter()
                .any(|shell| OsStr::new(shell) == name)
            {
                continue;
            }
            assert_eq!(seen.get(&name), Some(&value), "for {name:?}");
            checked += 1;
        }
        assert!(checked > 0);
    }

    #[test]
    fn a_request_past_its_deadline_is_timed_out() {
        let (_dir, path) = script("sleep 5");
        let umbriel = Umbriel::in_environment(
            path,
            [(
                OsString::from("PATH"),
                std::env::var_os("PATH").expect("PATH is set"),
            )],
            Duration::from_millis(100),
        );
        let started = Instant::now();

        let result = umbriel.windows();

        assert!(matches!(result, Err(UmbrielError::TimedOut { .. })));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn an_environment_client_runs_the_same_calls() {
        let stub = StubUmbriel::new()
            .reply("windows", r#"{"ok": [{"id": "w1"}]}"#)
            .reply("config", "8\n");
        let umbriel = stub.isolated_client(Duration::from_secs(10));

        assert_eq!(
            umbriel.windows().expect("call succeeds"),
            json!([{"id": "w1"}])
        );
        assert_eq!(
            umbriel.config_get("layout.gap").expect("call succeeds"),
            "8"
        );
        umbriel.msg(["window-focus", "w1"]).expect("msg succeeds");
        assert_eq!(
            stub.calls(),
            [
                "windows --json",
                "config get layout.gap",
                "msg window-focus w1"
            ]
        );
    }

    #[test]
    fn an_err_reply_fails_with_umbriels_message() {
        let stub = StubUmbriel::new().reply("msg", r#"{"err": "no such workspace"}"#);

        let error = stub
            .isolated_client(Duration::from_secs(10))
            .msg(["workspace-switch", "--index", "9"])
            .expect_err("an err reply fails");

        assert!(matches!(
            &error,
            UmbrielError::Failed { detail, .. } if detail == "no such workspace"
        ));
        assert!(error.to_string().ends_with(": no such workspace"));
    }

    #[test]
    fn an_err_reply_is_not_a_failure_for_the_inheriting_client() {
        let stub = StubUmbriel::new().reply("msg", r#"{"err": "no such workspace"}"#);

        stub.client()
            .msg(["window-focus", "w1"])
            .expect("msg succeeds");
    }

    #[test]
    fn a_failure_without_a_message_has_the_status_alone() {
        let stub = StubUmbriel::new().failing("msg");

        let error = stub
            .isolated_client(Duration::from_secs(10))
            .msg(["window-focus", "w1"])
            .expect_err("call fails");

        assert!(matches!(
            &error,
            UmbrielError::Failed { detail, .. } if detail.is_empty()
        ));
        assert!(error.to_string().ends_with(&format!(
            "failed: {}",
            std::process::Command::new("sh")
                .args(["-c", "exit 3"])
                .status()
                .expect("sh runs")
        )));
    }

    #[test]
    fn a_failure_carries_what_umbriel_printed_to_stderr() {
        let (_dir, path) = script("echo ' cannot reach the compositor ' >&2; exit 1");
        let umbriel = Umbriel::in_environment(path, [], Duration::from_secs(10));

        let error = umbriel.outputs().expect_err("call fails");

        assert!(matches!(
            &error,
            UmbrielError::Failed { detail, .. } if detail == "cannot reach the compositor"
        ));
    }

    #[test]
    fn a_missing_program_is_a_spawn_error_for_an_environment_client() {
        let umbriel = Umbriel::in_environment("/nonexistent/umbriel", [], Duration::from_secs(10));

        assert!(matches!(
            umbriel.workspaces(),
            Err(UmbrielError::Spawn { .. })
        ));
    }

    #[test]
    fn the_focused_window_is_its_id_or_none() {
        let cases = [
            (r#"{"id": "w7"}"#, Some("w7")),
            (r#"{"ok": {"id": 7}}"#, Some("7")),
            (r#"{"id": null}"#, None),
            (r#"{"id": false}"#, None),
            (r#"{"ok": null}"#, None),
            (r#"{"title": "no id"}"#, None),
        ];

        for (stdout, expected) in cases {
            let stub = StubUmbriel::new().reply("focused-window", stdout);

            for umbriel in [stub.client(), stub.isolated_client(Duration::from_secs(10))] {
                assert_eq!(
                    umbriel.focused_window().expect("call succeeds").as_deref(),
                    expected,
                    "for {stdout:?}"
                );
            }
        }
    }

    #[test]
    fn no_focused_window_is_not_an_error() {
        let stub = StubUmbriel::new().reply("focused-window", r#"{"err": "no focused window"}"#);
        let (_dir, path) = script("echo 'error: no focused window' >&2; exit 1");

        assert_eq!(
            stub.isolated_client(Duration::from_secs(10))
                .focused_window()
                .expect("call succeeds"),
            None
        );
        assert_eq!(
            Umbriel::in_environment(path.clone(), [], Duration::from_secs(10))
                .focused_window()
                .expect("call succeeds"),
            None
        );
        assert_eq!(
            Umbriel::new(path).focused_window().expect("call succeeds"),
            None
        );
    }

    #[test]
    fn another_focused_window_failure_is_an_error() {
        let stub = StubUmbriel::new().reply("focused-window", r#"{"err": "compositor gone"}"#);
        let failing = StubUmbriel::new().failing("focused-window");
        let not_json = StubUmbriel::new().reply("focused-window", "not json");

        assert!(matches!(
            stub.isolated_client(Duration::from_secs(10)).focused_window(),
            Err(UmbrielError::Failed { detail, .. }) if detail == "compositor gone"
        ));
        assert!(matches!(
            failing.client().focused_window(),
            Err(UmbrielError::Failed { .. })
        ));
        assert!(matches!(
            not_json.client().focused_window(),
            Err(UmbrielError::InvalidJson { .. })
        ));
    }

    mod powered_off_recording {
        use serde_json::Value;

        use super::super::test_support::powered_off::{
            OUTPUTS, WAITING_PID, WINDOWS, WINDOWS_WITH_WAITING, WORKSPACES, unknown_output,
        };

        fn entries(text: &str) -> Vec<Value> {
            serde_json::from_str(text).expect("a recorded array")
        }

        #[test]
        fn no_recorded_entry_holds_a_title() {
            for text in [OUTPUTS, WORKSPACES, WINDOWS, WINDOWS_WITH_WAITING] {
                assert!(!text.contains("\"title\""), "{text}");
            }
        }

        #[test]
        fn both_monitors_are_recorded_as_powered_off() {
            let outputs = entries(OUTPUTS);

            assert_eq!(outputs.len(), 2);
            assert!(outputs.iter().all(|output| output["powered"] == false));
        }

        #[test]
        fn the_spawned_window_waits_on_no_workspace_and_no_output() {
            let waiting: Vec<Value> = entries(WINDOWS_WITH_WAITING)
                .into_iter()
                .filter(|window| window["pid"] == WAITING_PID)
                .collect();

            assert_eq!(waiting.len(), 1);
            assert_eq!(waiting[0]["workspace"], "");
            assert_eq!(waiting[0]["output"], "");
            assert_eq!(
                entries(WINDOWS).len() + 1,
                entries(WINDOWS_WITH_WAITING).len()
            );
        }

        #[test]
        fn a_refusal_names_the_output() {
            assert_eq!(unknown_output("DP-3"), "error: unknown output: DP-3");
        }
    }
}
