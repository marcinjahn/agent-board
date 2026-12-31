//! What the umbriel placement asks of the window manager, and how umbriel answers it.
//!
//! Only the fields the placement needs are read from umbriel's replies; a window's title and
//! the rest of its listing entry are never kept.

use serde_json::{Map, Value};

use crate::placement::WindowManagerFailure;
use crate::umbriel::{Umbriel, UmbrielError, jq_text};

/// What umbriel 1.1.0 prints when it finds no compositor to talk to.
const UNREACHABLE_TEXTS: [&str; 2] = [
    "cannot connect to umbriel socket",
    "cannot find umbriel socket",
];

/// Why the window manager could not answer or do what was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub(super) struct CompositorError(pub(super) WindowManagerFailure);

impl From<UmbrielError> for CompositorError {
    fn from(error: UmbrielError) -> Self {
        Self(match error {
            UmbrielError::Failed {
                command,
                status,
                detail,
            } => {
                if UNREACHABLE_TEXTS.iter().any(|text| detail.contains(text)) {
                    WindowManagerFailure::Unreachable(detail)
                } else {
                    WindowManagerFailure::Refused {
                        words: if detail.is_empty() {
                            status.to_string()
                        } else {
                            detail
                        },
                        request: command,
                    }
                }
            }
            error @ (UmbrielError::Spawn { .. }
            | UmbrielError::TimedOut { .. }
            | UmbrielError::InvalidJson { .. }) => {
                WindowManagerFailure::NotAnswering(error.to_string())
            }
        })
    }
}

/// A monitor connected to the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Output {
    /// The connector name, such as `DP-3`.
    pub(super) name: String,
    /// The monitor's identity, umbriel's `config_name` (make, model and serial), which stays
    /// the same when the connector name changes with a replug.
    pub(super) config_name: Option<String>,
    pub(super) enabled: bool,
    /// Whether the monitor is powered; an enabled output that is not is powered off, and the
    /// window manager refuses every workspace request that names it.
    pub(super) powered: bool,
    /// Whether the window manager calls it the focused output. This follows the pointer and the
    /// last workspace switch, not the keyboard focus.
    pub(super) focused: bool,
    /// The id of the workspace it shows.
    pub(super) active_workspace: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Workspace {
    /// Unique for the window manager's lifetime, unlike the name and the index.
    pub(super) id: String,
    pub(super) name: String,
    /// The 1-based position on its output.
    pub(super) index: u32,
    pub(super) output: String,
    /// `None` when the window manager did not say.
    pub(super) window_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Window {
    pub(super) id: String,
    /// `None` for a window that publishes no process id.
    pub(super) pid: Option<u32>,
    /// The id of the workspace it is on; empty for a window on no workspace.
    pub(super) workspace: String,
    /// Empty for a window on no output.
    pub(super) output: String,
}

/// The window manager as the placement uses it: four queries and the only three requests the
/// placement ever sends.
pub(super) trait Compositor {
    fn outputs(&self) -> Result<Vec<Output>, CompositorError>;

    fn workspaces(&self) -> Result<Vec<Workspace>, CompositorError>;

    fn windows(&self) -> Result<Vec<Window>, CompositorError>;

    /// The id of the window that has the keyboard, `None` when there is none or the window
    /// manager cannot tell.
    fn focused_window(&self) -> Option<String>;

    /// Shows the workspace at `index` on `output`, which also gives `output` the focus.
    fn switch(&self, index: u32, output: &str) -> Result<(), CompositorError>;

    /// Starts `command`, a command line for the shell.
    fn spawn(&self, command: &str) -> Result<(), CompositorError>;

    /// Gives `window` the keyboard focus.
    fn focus(&self, window: &str) -> Result<(), CompositorError>;
}

impl Compositor for Umbriel {
    fn outputs(&self) -> Result<Vec<Output>, CompositorError> {
        read_list("outputs", Umbriel::outputs(self)?, |output| {
            Some(Output {
                name: text(output, "name")?,
                config_name: string(output, "config_name"),
                enabled: flag(output, "enabled").unwrap_or(false),
                powered: flag(output, "powered").unwrap_or(true),
                focused: flag(output, "focused").unwrap_or(false),
                active_workspace: text(output, "active_workspace").unwrap_or_default(),
            })
        })
    }

    fn workspaces(&self) -> Result<Vec<Workspace>, CompositorError> {
        read_list("workspaces", Umbriel::workspaces(self)?, |workspace| {
            let id = text(workspace, "id")?;
            Some(Workspace {
                name: text(workspace, "name").unwrap_or_else(|| id.clone()),
                id,
                index: workspace
                    .get("index")?
                    .as_u64()
                    .and_then(|index| u32::try_from(index).ok())?,
                output: text(workspace, "output")?,
                window_count: workspace.get("window_count").and_then(Value::as_u64),
            })
        })
    }

    fn windows(&self) -> Result<Vec<Window>, CompositorError> {
        read_list("windows", Umbriel::windows(self)?, |window| {
            Some(Window {
                id: text(window, "id")?,
                pid: window
                    .get("pid")
                    .and_then(Value::as_u64)
                    .and_then(|pid| u32::try_from(pid).ok()),
                workspace: text(window, "workspace").unwrap_or_default(),
                output: text(window, "output").unwrap_or_default(),
            })
        })
    }

    fn focused_window(&self) -> Option<String> {
        // How umbriel answers when nothing has the keyboard is not certain, so every failure
        // counts as no focused window.
        Umbriel::focused_window(self).unwrap_or_else(|error| {
            tracing::debug!("taking the focused window as none: {error}");
            None
        })
    }

    fn switch(&self, index: u32, output: &str) -> Result<(), CompositorError> {
        Ok(self.msg([
            "workspace-switch",
            "--index",
            &index.to_string(),
            "--output",
            output,
        ])?)
    }

    fn spawn(&self, command: &str) -> Result<(), CompositorError> {
        Ok(self.msg(["spawn", command])?)
    }

    fn focus(&self, window: &str) -> Result<(), CompositorError> {
        Ok(self.msg(["window-focus", window])?)
    }
}

/// The entries of a list umbriel printed, as an array or as an object of values. Entries that
/// are not objects or lack a field `read` needs are skipped.
fn read_list<T>(
    what: &str,
    list: Value,
    read: impl Fn(&Map<String, Value>) -> Option<T>,
) -> Result<Vec<T>, CompositorError> {
    let entries = match list {
        Value::Array(entries) => entries,
        Value::Object(entries) => entries.into_iter().map(|(_, entry)| entry).collect(),
        _ => {
            return Err(CompositorError(WindowManagerFailure::NotAnswering(
                format!("umbriel's {what} are not a list"),
            )));
        }
    };
    Ok(entries
        .iter()
        .filter_map(Value::as_object)
        .filter_map(read)
        .collect())
}

/// A field as text, `None` when it is missing, `null` or empty.
fn text(entry: &Map<String, Value>, key: &str) -> Option<String> {
    entry
        .get(key)
        .filter(|value| !value.is_null())
        .map(jq_text)
        .filter(|text| !text.is_empty())
}

/// A field that must be a string, `None` when it is anything else or blank.
fn string(entry: &Map<String, Value>, key: &str) -> Option<String> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
}

/// A field that must be a boolean, `None` when it is anything else.
fn flag(entry: &Map<String, Value>, key: &str) -> Option<bool> {
    entry.get(key).and_then(Value::as_bool)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::umbriel::test_support::{StubUmbriel, powered_off};

    use super::*;

    fn client(stub: &StubUmbriel) -> Umbriel {
        stub.isolated_client(Duration::from_secs(10))
    }

    #[test]
    fn the_confirmed_shapes_are_read() {
        let stub = StubUmbriel::new()
            .reply(
                "outputs",
                r#"[{"name": "eDP-1", "config_name": "Panora Group Limited 0x1A2B Unknown", "serial": "", "enabled": true, "focused": false, "active_workspace": "ws-1", "scale": 1.5},
                    {"name": "DP-3", "config_name": "XY Electronics XY BRIGHTVUE 000000000000", "enabled": true, "focused": true, "active_workspace": "ws-3"}]"#,
            )
            .reply(
                "workspaces",
                r#"[{"id": "ws-4", "name": "2", "index": 2, "output": "eDP-1", "window_count": 0, "layout": "scrolling"},
                    {"id": "ws-1", "name": "1", "index": 1, "output": "eDP-1", "window_count": 3}]"#,
            )
            .reply(
                "windows",
                r#"[{"id": "854dc9d5", "pid": 4242, "app_id": "Alacritty", "workspace": "ws-1", "output": "eDP-1", "focused": true}]"#,
            );
        let umbriel = client(&stub);

        assert_eq!(
            Compositor::outputs(&umbriel).expect("outputs are read"),
            [
                Output {
                    name: "eDP-1".into(),
                    config_name: Some("Panora Group Limited 0x1A2B Unknown".into()),
                    enabled: true,
                    powered: true,
                    focused: false,
                    active_workspace: "ws-1".into(),
                },
                Output {
                    name: "DP-3".into(),
                    config_name: Some("XY Electronics XY BRIGHTVUE 000000000000".into()),
                    enabled: true,
                    powered: true,
                    focused: true,
                    active_workspace: "ws-3".into(),
                },
            ]
        );
        assert_eq!(
            Compositor::workspaces(&umbriel).expect("workspaces are read"),
            [
                Workspace {
                    id: "ws-4".into(),
                    name: "2".into(),
                    index: 2,
                    output: "eDP-1".into(),
                    window_count: Some(0),
                },
                Workspace {
                    id: "ws-1".into(),
                    name: "1".into(),
                    index: 1,
                    output: "eDP-1".into(),
                    window_count: Some(3),
                },
            ]
        );
        assert_eq!(
            Compositor::windows(&umbriel).expect("windows are read"),
            [Window {
                id: "854dc9d5".into(),
                pid: Some(4242),
                workspace: "ws-1".into(),
                output: "eDP-1".into(),
            }]
        );
    }

    #[test]
    fn entries_without_what_the_placement_needs_are_skipped() {
        let stub = StubUmbriel::new()
            .reply(
                "outputs",
                r#"{"a": {"name": "DP-3", "active_workspace": "ws-2"}, "b": {"enabled": true}, "c": 7}"#,
            )
            .reply(
                "workspaces",
                r#"[{"id": "ws-2", "index": 1, "output": "DP-3"}, {"id": "ws-3", "output": "DP-3"}, null]"#,
            )
            .reply(
                "windows",
                r#"[{"id": "x11", "pid": -1, "workspace": "ws-2"}, {"pid": 5}]"#,
            );
        let umbriel = client(&stub);

        assert_eq!(
            Compositor::outputs(&umbriel).expect("outputs are read"),
            [Output {
                name: "DP-3".into(),
                config_name: None,
                enabled: false,
                powered: true,
                focused: false,
                active_workspace: "ws-2".into(),
            }]
        );
        assert_eq!(
            Compositor::workspaces(&umbriel).expect("workspaces are read"),
            [Workspace {
                id: "ws-2".into(),
                name: "ws-2".into(),
                index: 1,
                output: "DP-3".into(),
                window_count: None,
            }]
        );
        assert_eq!(
            Compositor::windows(&umbriel).expect("windows are read"),
            [Window {
                id: "x11".into(),
                pid: None,
                workspace: "ws-2".into(),
                output: String::new(),
            }]
        );
    }

    #[test]
    fn an_identity_that_is_not_usable_text_is_absent_and_keeps_its_output() {
        let stub = StubUmbriel::new().reply(
            "outputs",
            r#"[{"name": "DP-1", "config_name": null},
                {"name": "DP-2"},
                {"name": "DP-3", "config_name": ""},
                {"name": "DP-4", "config_name": "  "},
                {"name": "DP-5", "config_name": 7},
                {"name": "DP-6", "config_name": {"make": "LG"}}]"#,
        );

        let outputs = Compositor::outputs(&client(&stub)).expect("outputs are read");

        assert_eq!(
            outputs
                .iter()
                .map(|output| (output.name.as_str(), output.config_name.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("DP-1", None),
                ("DP-2", None),
                ("DP-3", None),
                ("DP-4", None),
                ("DP-5", None),
                ("DP-6", None),
            ]
        );
    }

    #[test]
    fn outputs_powered_off_by_idle_are_read_as_not_powered() {
        let stub = StubUmbriel::new().reply("outputs", powered_off::OUTPUTS);

        let outputs = Compositor::outputs(&client(&stub)).expect("outputs are read");

        assert_eq!(
            outputs
                .iter()
                .map(|output| (output.name.as_str(), output.enabled, output.powered))
                .collect::<Vec<_>>(),
            [("eDP-1", true, false), ("DP-3", true, false)]
        );
    }

    #[test]
    fn a_power_flag_that_is_missing_or_not_a_boolean_is_powered() {
        let stub = StubUmbriel::new().reply(
            "outputs",
            r#"[{"name": "DP-1"},
                {"name": "DP-2", "powered": null},
                {"name": "DP-3", "powered": "false"},
                {"name": "DP-4", "powered": 0},
                {"name": "DP-5", "powered": true},
                {"name": "DP-6", "powered": false}]"#,
        );

        let outputs = Compositor::outputs(&client(&stub)).expect("outputs are read");

        assert_eq!(
            outputs
                .iter()
                .map(|output| (output.name.as_str(), output.powered))
                .collect::<Vec<_>>(),
            [
                ("DP-1", true),
                ("DP-2", true),
                ("DP-3", true),
                ("DP-4", true),
                ("DP-5", true),
                ("DP-6", false),
            ]
        );
    }

    #[test]
    fn a_waiting_window_is_on_no_workspace_and_no_output() {
        let stub = StubUmbriel::new().reply("windows", powered_off::WINDOWS_WITH_WAITING);

        let windows = Compositor::windows(&client(&stub)).expect("windows are read");

        assert_eq!(
            windows
                .iter()
                .find(|window| window.pid == Some(powered_off::WAITING_PID)),
            Some(&Window {
                id: "a80ee8bc0af81d5bc9935635ff2c7757".into(),
                pid: Some(powered_off::WAITING_PID),
                workspace: String::new(),
                output: String::new(),
            })
        );
        assert_eq!(windows.len(), 3);
    }

    #[test]
    fn a_reply_that_is_not_a_list_is_an_error() {
        let stub = StubUmbriel::new().reply("outputs", r#""DP-3""#);

        assert_eq!(
            Compositor::outputs(&client(&stub)),
            Err(CompositorError(WindowManagerFailure::NotAnswering(
                "umbriel's outputs are not a list".into()
            )))
        );
    }

    #[test]
    fn a_failing_focused_window_query_is_no_focused_window() {
        for stub in [
            StubUmbriel::new().failing("focused-window"),
            StubUmbriel::new().reply("focused-window", ""),
            StubUmbriel::new().reply("focused-window", "[]"),
            StubUmbriel::new().reply("focused-window", r#"{"err": "no focused window"}"#),
        ] {
            assert_eq!(Compositor::focused_window(&client(&stub)), None);
        }
        let stub = StubUmbriel::new().reply("focused-window", r#"{"id": "854dc9d5", "pid": 1}"#);
        assert_eq!(
            Compositor::focused_window(&client(&stub)).as_deref(),
            Some("854dc9d5")
        );
    }

    #[test]
    fn a_compositor_that_cannot_be_reached_is_unreachable_in_umbriels_words() {
        for words in [
            "error: cannot connect to umbriel socket (is the compositor running?)",
            "error: cannot find umbriel socket (is the compositor running?)",
        ] {
            let (_dir, umbriel) = stand_in(&format!("printf '%s\\n' '{words}' >&2; exit 1"));

            let error = Compositor::outputs(&umbriel).expect_err("outputs fail");

            assert_eq!(error.0, WindowManagerFailure::Unreachable(words.to_owned()));
        }
    }

    #[test]
    fn a_refused_request_carries_the_request_and_umbriels_words() {
        let (dir, umbriel) = stand_in("printf '%s\\n' 'error: unknown output: DP-3' >&2; exit 1");

        let error = Compositor::switch(&umbriel, 3, "DP-3").expect_err("switch fails");

        assert_eq!(
            error.0,
            WindowManagerFailure::Refused {
                request: format!(
                    "{}/umbriel msg workspace-switch --index 3 --output DP-3",
                    dir.path().display()
                ),
                words: "error: unknown output: DP-3".to_owned(),
            }
        );
    }

    #[test]
    fn a_refusal_without_words_carries_the_exit_status() {
        let (dir, umbriel) = stand_in("exit 1");

        let error = Compositor::outputs(&umbriel).expect_err("outputs fail");

        assert_eq!(
            error.0,
            WindowManagerFailure::Refused {
                request: format!("{}/umbriel outputs --json", dir.path().display()),
                words: "exit status: 1".to_owned(),
            }
        );
    }

    #[test]
    fn an_err_reply_is_a_refusal() {
        let (dir, umbriel) = stand_in("printf '%s' '{\"err\": \"unknown workspace: 3\"}'");

        let error = Compositor::windows(&umbriel).expect_err("windows fail");

        assert_eq!(
            error.0,
            WindowManagerFailure::Refused {
                request: format!("{}/umbriel windows --json", dir.path().display()),
                words: "unknown workspace: 3".to_owned(),
            }
        );
    }

    #[test]
    fn an_umbriel_that_cannot_run_does_not_answer() {
        let umbriel = Umbriel::in_environment("/nonexistent/umbriel", [], Duration::from_secs(10));

        let error = Compositor::outputs(&umbriel).expect_err("outputs fail");

        assert!(
            matches!(&error.0, WindowManagerFailure::NotAnswering(detail)
                if detail.starts_with("cannot run `/nonexistent/umbriel outputs --json`")),
            "{error:?}"
        );
    }

    #[test]
    fn a_reply_that_is_not_json_does_not_answer() {
        let (_dir, umbriel) = stand_in("printf '%s' 'not json'");

        let error = Compositor::outputs(&umbriel).expect_err("outputs fail");

        assert!(
            matches!(&error.0, WindowManagerFailure::NotAnswering(detail)
                if detail.contains("outputs --json` did not print JSON")),
            "{error:?}"
        );
    }

    #[test]
    fn a_request_past_its_deadline_does_not_answer() {
        let (_dir, umbriel) = stand_in_within("sleep 5", Duration::from_millis(100));

        let error = Compositor::outputs(&umbriel).expect_err("outputs fail");

        assert!(
            matches!(&error.0, WindowManagerFailure::NotAnswering(detail)
                if detail.ends_with("outputs --json` did not answer in time")),
            "{error:?}"
        );
    }

    /// A `umbriel` whose whole behaviour is `body`, a shell script.
    fn stand_in(body: &str) -> (tempfile::TempDir, Umbriel) {
        stand_in_within(body, Duration::from_secs(10))
    }

    /// Like [`stand_in`], with requests given up on after `deadline`.
    fn stand_in_within(body: &str, deadline: Duration) -> (tempfile::TempDir, Umbriel) {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::TempDir::new().expect("temp dir is created");
        let path = dir.path().join("umbriel");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("script is written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("script is made executable");
        let umbriel = Umbriel::in_environment(path, [], deadline);
        (dir, umbriel)
    }
}
