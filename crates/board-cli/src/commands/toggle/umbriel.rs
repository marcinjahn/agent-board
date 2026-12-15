//! The `umbriel` window manager's command line.
//!
//! Every `--json` call prints either the value itself or an `{"ok": value}` envelope; both are
//! read as the value.

use std::ffi::{OsStr, OsString};
use std::io;
use std::process::{Command, ExitStatus, Stdio};

use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum UmbrielError {
    #[error("cannot run `{command}`: {source}")]
    Spawn {
        command: String,
        #[source]
        source: io::Error,
    },
    #[error("`{command}` failed: {status}")]
    Failed { command: String, status: ExitStatus },
    #[error("`{command}` did not print JSON: {source}")]
    InvalidJson {
        command: String,
        #[source]
        source: serde_json::Error,
    },
}

/// A client of the `umbriel` program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Umbriel {
    program: OsString,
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
        let payload = payload(serde_json::from_slice(&stdout).ok()?);
        let id = payload
            .get("id")
            .filter(|id| !matches!(id, Value::Null | Value::Bool(false)))?;
        Some(jq_text(id).trim_end_matches('\n').to_owned())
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

    /// Waits until the window manager has applied what was asked of it.
    ///
    /// # Errors
    ///
    /// Returns [`UmbrielError`] when `umbriel settle` fails.
    pub fn settle(&self) -> Result<(), UmbrielError> {
        self.run(&[OsString::from("settle")], Stdio::inherit())
            .map(drop)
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

    fn run(&self, args: &[OsString], stderr: Stdio) -> Result<Vec<u8>, UmbrielError> {
        let output = Command::new(&self.program)
            .args(args)
            .stdin(Stdio::null())
            .stderr(stderr)
            .output()
            .map_err(|source| UmbrielError::Spawn {
                command: self.describe(args),
                source,
            })?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(UmbrielError::Failed {
                command: self.describe(args),
                status: output.status,
            })
        }
    }

    fn describe(&self, args: &[OsString]) -> String {
        std::iter::once(&self.program)
            .chain(args)
            .map(|word| word.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The value of an `{"ok": value}` envelope, or else the value itself.
fn payload(value: Value) -> Value {
    match value {
        Value::Object(mut object) => object.remove("ok").unwrap_or(Value::Object(object)),
        other => other,
    }
}

/// The text `jq -r` prints for a value: a string raw, anything else as compact JSON.
pub(super) fn jq_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
pub(super) mod test_support {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::Umbriel;

    /// A `umbriel` stand-in: a shell script that prints the canned reply of its subcommand, or
    /// fails when told to, and records every call.
    pub struct StubUmbriel {
        dir: TempDir,
    }

    impl StubUmbriel {
        pub fn new() -> Self {
            let dir = TempDir::new().expect("temp dir is created");
            let script = dir.path().join("umbriel");
            fs::write(
                &script,
                "#!/bin/sh\n\
                 dir=$(dirname \"$0\")\n\
                 echo \"$*\" >>\"$dir/calls\"\n\
                 [ -f \"$dir/$1.fail\" ] && exit 3\n\
                 [ -f \"$dir/$1.out\" ] && cat \"$dir/$1.out\"\n\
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

        /// Makes `umbriel <subcommand> ...` exit with a failure.
        pub fn failing(self, subcommand: &str) -> Self {
            fs::write(self.dir.path().join(format!("{subcommand}.fail")), "")
                .expect("failure is written");
            self
        }

        pub fn client(&self) -> Umbriel {
            Umbriel::new(self.dir.path().join("umbriel"))
        }

        /// The arguments of every call so far, one line each.
        pub fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.dir.path().join("calls"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::test_support::StubUmbriel;
    use super::*;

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
            .failing("msg")
            .failing("settle");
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
        assert!(matches!(umbriel.settle(), Err(UmbrielError::Failed { .. })));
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
    fn messages_and_settling_discard_their_output() {
        let stub = StubUmbriel::new()
            .reply("msg", "noise\n")
            .reply("settle", "noise\n");
        let umbriel = stub.client();

        umbriel
            .msg(["window-set-primary-extent", "0.6"])
            .expect("msg succeeds");
        umbriel.settle().expect("settle succeeds");

        assert_eq!(
            stub.calls(),
            ["msg window-set-primary-extent 0.6", "settle"]
        );
    }
}
