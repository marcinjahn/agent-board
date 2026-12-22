//! Choosing the session whose board `toggle` opens.
//!
//! The window manager's own answers are read with jq's typing: a value that is not a string
//! compares and prints as its JSON text, and a missing key reads as `null`.

use std::collections::HashMap;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use board_core::procfs;
use board_desktop::umbriel::{Umbriel, UmbrielError, jq_text};
use serde_json::{Map, Value};

use crate::context::Context;
use crate::registry::sessions_dir;

#[derive(Debug, thiserror::Error)]
pub enum ViewError {
    #[error(transparent)]
    Umbriel(#[from] UmbrielError),
    #[error("umbriel's windows are not a list of windows")]
    MalformedWindows,
}

/// The windows the user is looking at: those of the focused workspace, plus a scratchpad shown
/// over it, whose windows belong to no workspace.
///
/// `focused` is rewritten to mean the one window that has the keyboard, since umbriel reports it
/// per workspace and never for a scratchpad.
///
/// # Errors
///
/// Returns [`ViewError`] when umbriel cannot list the workspaces or the windows.
pub fn windows_in_view(umbriel: &Umbriel) -> Result<Vec<Value>, ViewError> {
    let workspace = focused_workspace(umbriel.workspaces()?);
    let focused = umbriel.focused_window_id().unwrap_or_default();
    let windows = elements(umbriel.windows()?).ok_or(ViewError::MalformedWindows)?;

    let workspace_id = match workspace.get("id") {
        Some(id) if is_truthy(id) => jq_text(id),
        _ => String::new(),
    };
    let workspace_output = workspace.get("output").unwrap_or(&Value::Null);

    let mut in_view = Vec::new();
    for window in windows {
        let mut window = match window {
            Value::Object(window) => window,
            Value::Null => Map::new(),
            _ => return Err(ViewError::MalformedWindows),
        };
        let on_workspace = jq_text(window.get("workspace").unwrap_or(&Value::Null)) == workspace_id;
        if on_workspace || is_shown_scratchpad(&window, workspace_output) {
            let has_keyboard = window
                .get("id")
                .is_some_and(|id| id.as_str() == Some(focused.as_str()));
            window.insert("focused".to_owned(), Value::Bool(has_keyboard));
            in_view.push(Value::Object(window));
        }
    }
    Ok(in_view)
}

/// The session running in the focused window, or else the most recently registered session
/// running in any window in view, as its terminal's window id and its session file.
///
/// Sessions are matched to windows on every toggle, so a board follows its terminal from
/// workspace to workspace and into a scratchpad.
#[must_use]
pub fn session_in_view(ctx: &Context, windows: &[Value]) -> Option<(String, PathBuf)> {
    let window_of = windows_by_pid(windows);
    let mut fallback = None;
    for candidate in candidates(ctx) {
        if !candidate.is_running() {
            continue;
        }
        let Some(window) = window_above(&candidate.terminal_pid, &window_of) else {
            continue;
        };
        if window.focused {
            return Some((window.id.clone(), candidate.file));
        }
        fallback.get_or_insert_with(|| (window.id.clone(), candidate.file));
    }
    fallback
}

/// The first workspace that is focused, or an empty one.
fn focused_workspace(workspaces: Value) -> Map<String, Value> {
    for workspace in elements(workspaces).unwrap_or_default() {
        match workspace {
            Value::Object(workspace) if workspace.get("focused").is_some_and(is_truthy) => {
                return workspace;
            }
            Value::Object(_) | Value::Null => {}
            // jq cannot look into the other values, which ends the search.
            _ => break,
        }
    }
    Map::new()
}

/// The items of an array, or the values of an object.
fn elements(value: Value) -> Option<Vec<Value>> {
    match value {
        Value::Array(items) => Some(items),
        Value::Object(object) => Some(object.into_iter().map(|(_, item)| item).collect()),
        _ => None,
    }
}

/// jq's idea of true: everything except `null` and `false`.
fn is_truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
}

/// A scratchpad window is shown over the workspace when it is visible on the workspace's output.
fn is_shown_scratchpad(window: &Map<String, Value>, workspace_output: &Value) -> bool {
    let in_scratchpad = window
        .get("scratchpad")
        .is_some_and(|scratchpad| is_truthy(scratchpad) && scratchpad.as_str() != Some(""));
    in_scratchpad
        && window.get("visible").is_some_and(is_truthy)
        && window.get("output").unwrap_or(&Value::Null) == workspace_output
}

struct WindowInView {
    id: String,
    focused: bool,
}

/// The windows by their process id. Of several windows with one pid, the last one counts.
fn windows_by_pid(windows: &[Value]) -> HashMap<String, WindowInView> {
    let field = |window: &Value, key: &str| jq_text(window.get(key).unwrap_or(&Value::Null));
    windows
        .iter()
        .map(|window| {
            (
                field(window, "pid"),
                WindowInView {
                    id: field(window, "id"),
                    focused: field(window, "focused") == "true",
                },
            )
        })
        .collect()
}

/// The window of the process or of its nearest ancestor that has one.
fn window_above<'a>(
    pid: &str,
    window_of: &'a HashMap<String, WindowInView>,
) -> Option<&'a WindowInView> {
    let mut pid = pid.parse::<u32>().ok()?;
    loop {
        if let Some(window) = window_of.get(&pid.to_string()) {
            return Some(window);
        }
        if pid <= 1 {
            return None;
        }
        pid = procfs::parent(pid)?;
    }
}

/// A registered session that has a terminal, as its registry file records it.
struct Candidate {
    registered_at: String,
    terminal_pid: String,
    file: PathBuf,
}

impl Candidate {
    /// Pids get reused, at the latest after a reboot, so a process only counts as a session's
    /// terminal if it was already running when the session registered.
    fn is_running(&self) -> bool {
        let started_before_registering = || {
            let pid = self.terminal_pid.parse().ok()?;
            let age = i64::try_from(procfs::elapsed_seconds(pid)?).ok()?;
            let registered_at = board_core::time::parse(&self.registered_at).ok()?;
            Some(jiff::Timestamp::now().as_second() - age <= registered_at.as_second())
        };
        started_before_registering().unwrap_or(false)
    }
}

/// The registered sessions with a terminal, the most recently registered first.
///
/// Files that cannot be read or are not JSON objects are not sessions.
fn candidates(ctx: &Context) -> Vec<Candidate> {
    let dir = sessions_dir(ctx);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut candidates: Vec<(Vec<u8>, Candidate)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().as_bytes().ends_with(b".json"))
        .filter_map(|entry| {
            let file = entry.path();
            let session: Value = serde_json::from_str(&fs::read_to_string(&file).ok()?).ok()?;
            let terminal_pid = session.get("terminal_pid").filter(|pid| !pid.is_null())?;
            let registered_at = tsv_text(session.get("registered_at"))?;
            let terminal_pid = tsv_text(Some(terminal_pid))?;
            let mut sort_key = [registered_at.as_bytes(), terminal_pid.as_bytes()].join(&b'\t');
            sort_key.push(b'\t');
            sort_key.extend_from_slice(file.as_os_str().as_bytes());
            Some((
                sort_key,
                Candidate {
                    registered_at,
                    terminal_pid,
                    file,
                },
            ))
        })
        .collect();
    candidates.sort_by(|(a, _), (b, _)| b.cmp(a));
    candidates
        .into_iter()
        .map(|(_, candidate)| candidate)
        .collect()
}

/// A value as a cell of a tab-separated row, as jq's `@tsv` writes it: no `null`, and the
/// characters that would break the row escaped. Arrays and objects have no such text.
fn tsv_text(value: Option<&Value>) -> Option<String> {
    match value {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(text)) => Some(
            text.replace('\\', "\\\\")
                .replace('\t', "\\t")
                .replace('\n', "\\n")
                .replace('\r', "\\r"),
        ),
        Some(Value::Array(_) | Value::Object(_)) => None,
        Some(scalar) => Some(scalar.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, ChildStdin, Command, Stdio};

    use board_core::config::Endpoint;
    use board_desktop::umbriel::test_support::StubUmbriel;
    use jiff::Timestamp;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::checkout::Checkout;
    use crate::service::{ServerControl, Systemctl};

    fn ids(windows: &[Value]) -> Vec<&str> {
        windows
            .iter()
            .map(|window| window["id"].as_str().expect("ids are strings"))
            .collect()
    }

    fn view_stub(windows: &Value) -> StubUmbriel {
        StubUmbriel::new()
            .reply(
                "workspaces",
                r#"[{"id": 1, "output": "DP-1", "focused": false},
                    {"id": 2, "output": "DP-2", "focused": true},
                    {"id": 3, "output": "DP-2", "focused": true}]"#,
            )
            .reply("focused-window", r#"{"id": "w2"}"#)
            .reply("windows", &windows.to_string())
    }

    #[test]
    fn windows_of_the_focused_workspace_are_in_view() {
        let stub = view_stub(&json!([
            {"id": "w1", "workspace": 1, "scratchpad": ""},
            {"id": "w2", "workspace": 2, "scratchpad": ""},
            {"id": "w3", "workspace": "2", "scratchpad": ""},
            {"id": "w4", "workspace": 3, "scratchpad": ""},
        ]));

        let windows = windows_in_view(&stub.client()).expect("windows are listed");

        assert_eq!(ids(&windows), ["w2", "w3"]);
        assert_eq!(windows[0]["workspace"], 2);
    }

    #[test]
    fn a_visible_scratchpad_on_the_same_output_is_in_view() {
        let stub = view_stub(&json!([
            {"id": "same", "workspace": null, "scratchpad": "term", "visible": true, "output": "DP-2"},
            {"id": "other", "workspace": null, "scratchpad": "term", "visible": true, "output": "DP-1"},
            {"id": "hidden", "workspace": null, "scratchpad": "term", "visible": false, "output": "DP-2"},
            {"id": "plain", "workspace": null, "scratchpad": "", "visible": true, "output": "DP-2"},
            {"id": "unlisted", "workspace": null, "visible": true, "output": "DP-2"},
        ]));

        let windows = windows_in_view(&stub.client()).expect("windows are listed");

        assert_eq!(ids(&windows), ["same"]);
    }

    #[test]
    fn the_ok_envelope_is_unwrapped_everywhere() {
        let stub = StubUmbriel::new()
            .reply("workspaces", r#"{"ok": [{"id": 5, "focused": true}]}"#)
            .reply("focused-window", r#"{"ok": {"id": "w1"}}"#)
            .reply(
                "windows",
                r#"{"ok": [{"id": "w1", "workspace": 5}, {"id": "w2", "workspace": 6}]}"#,
            );

        let windows = windows_in_view(&stub.client()).expect("windows are listed");

        assert_eq!(ids(&windows), ["w1"]);
        assert_eq!(windows[0]["focused"], true);
    }

    #[test]
    fn focus_goes_to_the_window_with_the_focused_string_id() {
        let stub = view_stub(&json!([
            {"id": "w2", "workspace": 2},
            {"id": "w9", "workspace": 2, "focused": true},
            {"id": 2, "workspace": 2},
            {"workspace": 2},
        ]));

        let windows = windows_in_view(&stub.client()).expect("windows are listed");

        let focused: Vec<_> = windows.iter().map(|window| &window["focused"]).collect();
        assert_eq!(focused, [true, false, false, false]);
    }

    #[test]
    fn a_numeric_window_id_never_has_the_focus() {
        let stub =
            view_stub(&json!([{"id": 2, "workspace": 2}])).reply("focused-window", r#"{"id": 2}"#);

        let windows = windows_in_view(&stub.client()).expect("windows are listed");

        assert_eq!(windows[0]["focused"], false);
    }

    #[test]
    fn without_a_focused_workspace_only_windows_without_a_workspace_id_match() {
        let stub = StubUmbriel::new()
            .reply("workspaces", r#"[{"id": 1, "focused": false}]"#)
            .reply(
                "windows",
                r#"[{"id": "a", "workspace": 1}, {"id": "b", "workspace": ""}]"#,
            );

        let windows = windows_in_view(&stub.client()).expect("windows are listed");

        assert_eq!(ids(&windows), ["b"]);
        assert_eq!(windows[0]["focused"], false);
    }

    #[test]
    fn a_failing_umbriel_is_an_error() {
        let stub = view_stub(&json!([])).failing("workspaces");
        assert!(matches!(
            windows_in_view(&stub.client()),
            Err(ViewError::Umbriel(_))
        ));

        let stub = view_stub(&json!([])).failing("windows");
        assert!(matches!(
            windows_in_view(&stub.client()),
            Err(ViewError::Umbriel(_))
        ));
    }

    #[test]
    fn windows_that_are_not_a_list_are_an_error() {
        let stub = view_stub(&json!(null));

        assert!(matches!(
            windows_in_view(&stub.client()),
            Err(ViewError::MalformedWindows)
        ));
    }

    #[test]
    fn a_failing_focused_window_call_leaves_no_window_focused() {
        let stub = view_stub(&json!([{"id": "w2", "workspace": 2}])).failing("focused-window");

        let windows = windows_in_view(&stub.client()).expect("windows are listed");

        assert_eq!(windows[0]["focused"], false);
    }

    /// A shell standing in for a terminal emulator, with a child standing in for the shell of a
    /// session running in it.
    struct Terminal {
        emulator: Child,
        stdin: Option<ChildStdin>,
        session_pid: u32,
    }

    impl Terminal {
        fn spawn() -> Self {
            // The shell stops its child when its input closes.
            let mut emulator = Command::new("sh")
                .args(["-c", "sleep 60 & echo $!; read _; kill $!"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("sh is available");
            let mut line = String::new();
            BufReader::new(emulator.stdout.take().expect("stdout is piped"))
                .read_line(&mut line)
                .expect("the child's pid is printed");
            Self {
                stdin: emulator.stdin.take(),
                session_pid: line.trim().parse().expect("the pid is a number"),
                emulator,
            }
        }

        fn window(&self, id: &str, focused: bool) -> Value {
            json!({"id": id, "pid": self.emulator.id(), "focused": focused})
        }
    }

    impl Drop for Terminal {
        fn drop(&mut self) {
            drop(self.stdin.take());
            self.emulator.wait().expect("emulator is reaped");
        }
    }

    struct Fixture {
        state: TempDir,
        ctx: Context,
    }

    impl Fixture {
        fn new() -> Self {
            let state = TempDir::new().expect("temp dir is created");
            let ctx = Context {
                checkout: Checkout::of_binary(std::path::Path::new(
                    "/nonexistent/bin/session-board",
                )),
                endpoint: Endpoint {
                    state_dir: state.path().to_owned(),
                    port: 1,
                },
                control: ServerControl::Manual,
                systemctl: Systemctl::new("/nonexistent/systemctl"),
            };
            Self { state, ctx }
        }

        fn register_raw(&self, file: &str, content: &str) -> PathBuf {
            let dir = self.state.path().join("sessions");
            fs::create_dir_all(&dir).expect("sessions dir is created");
            let path = dir.join(file);
            fs::write(&path, content).expect("session is written");
            path
        }

        fn register(&self, sid: &str, registered_at: &str, terminal_pid: u32) -> PathBuf {
            self.register_raw(
                &format!("{sid}.json"),
                &json!({"sid": sid, "registered_at": registered_at, "terminal_pid": terminal_pid})
                    .to_string(),
            )
        }
    }

    /// Slightly ahead of now, because the start time of a process is only known to the second.
    fn registered_now() -> String {
        timestamp(5)
    }

    fn timestamp(seconds_from_now: i64) -> String {
        let at = Timestamp::from_second(Timestamp::now().as_second() + seconds_from_now)
            .expect("in range");
        board_core::time::format_seconds(at)
    }

    #[test]
    fn a_session_is_found_through_the_window_of_its_terminal() {
        let terminal = Terminal::spawn();
        let fixture = Fixture::new();
        let file = fixture.register("s1", &registered_now(), terminal.session_pid);

        let found = session_in_view(&fixture.ctx, &[terminal.window("w1", false)]);

        assert_eq!(found, Some(("w1".to_owned(), file)));
    }

    #[test]
    fn a_terminal_that_is_itself_a_window_is_found() {
        let terminal = Terminal::spawn();
        let fixture = Fixture::new();
        let file = fixture.register("s1", &registered_now(), terminal.emulator.id());

        let found = session_in_view(&fixture.ctx, &[terminal.window("w1", false)]);

        assert_eq!(found, Some(("w1".to_owned(), file)));
    }

    #[test]
    fn a_session_outside_every_window_is_not_found() {
        let terminal = Terminal::spawn();
        let other = Terminal::spawn();
        let fixture = Fixture::new();
        fixture.register("s1", &registered_now(), terminal.session_pid);

        assert_eq!(
            session_in_view(&fixture.ctx, &[other.window("w1", true)]),
            None
        );
        assert_eq!(session_in_view(&fixture.ctx, &[]), None);
    }

    #[test]
    fn the_session_in_the_focused_window_wins_over_a_more_recent_one() {
        let focused = Terminal::spawn();
        let unfocused = Terminal::spawn();
        let fixture = Fixture::new();
        let focused_file = fixture.register("old", &timestamp(4), focused.session_pid);
        fixture.register("new", &timestamp(5), unfocused.session_pid);
        let windows = [
            unfocused.window("unfocused", false),
            focused.window("focused", true),
        ];

        let found = session_in_view(&fixture.ctx, &windows);

        assert_eq!(found, Some(("focused".to_owned(), focused_file)));
    }

    #[test]
    fn without_focus_the_most_recent_session_wins() {
        let first = Terminal::spawn();
        let second = Terminal::spawn();
        let fixture = Fixture::new();
        fixture.register("a", &timestamp(4), first.session_pid);
        let newest = fixture.register("b", &timestamp(5), second.session_pid);
        let windows = [first.window("w1", false), second.window("w2", false)];

        let found = session_in_view(&fixture.ctx, &windows);

        assert_eq!(found, Some(("w2".to_owned(), newest)));
    }

    #[test]
    fn a_process_older_than_the_registration_is_a_reused_pid() {
        let terminal = Terminal::spawn();
        let fixture = Fixture::new();
        fixture.register("s1", &timestamp(-3600), terminal.session_pid);

        assert_eq!(
            session_in_view(&fixture.ctx, &[terminal.window("w1", true)]),
            None
        );
    }

    #[test]
    fn unusable_registry_files_are_skipped() {
        let terminal = Terminal::spawn();
        let fixture = Fixture::new();
        let pid = terminal.session_pid;
        let at = registered_now();
        fixture.register_raw("broken.json", "{not json");
        fixture.register_raw("array.json", "[1, 2]");
        fixture.register_raw("null.json", "null");
        fixture.register_raw(
            "no-terminal.json",
            &format!(r#"{{"registered_at": "{at}"}}"#),
        );
        fixture.register_raw(
            "null-terminal.json",
            &format!(r#"{{"registered_at": "{at}", "terminal_pid": null}}"#),
        );
        fixture.register_raw(
            "bad-pid.json",
            &format!(r#"{{"registered_at": "{at}", "terminal_pid": "{pid}x"}}"#),
        );
        fixture.register_raw(
            "bad-time.json",
            &format!(r#"{{"registered_at": "yesterday", "terminal_pid": {pid}}}"#),
        );
        fixture.register_raw("no-time.json", &format!(r#"{{"terminal_pid": {pid}}}"#));
        fixture.register_raw(
            "structured.json",
            &format!(r#"{{"registered_at": ["{at}"], "terminal_pid": {pid}}}"#),
        );
        fixture.register_raw(
            "not-a-session.txt",
            &format!(r#"{{"registered_at": "{at}", "terminal_pid": {pid}}}"#),
        );
        let good = fixture.register_raw(
            "good.json",
            &format!(r#"{{"registered_at": "{at}", "terminal_pid": {pid}}}"#),
        );

        let found = session_in_view(&fixture.ctx, &[terminal.window("w1", false)]);

        assert_eq!(found, Some(("w1".to_owned(), good)));
    }

    #[test]
    fn a_missing_registry_has_no_session() {
        let fixture = Fixture::new();

        assert_eq!(session_in_view(&fixture.ctx, &[]), None);
    }

    #[test]
    fn a_window_id_that_is_not_a_string_is_printed_as_json() {
        let terminal = Terminal::spawn();
        let fixture = Fixture::new();
        let file = fixture.register("s1", &registered_now(), terminal.session_pid);
        let window = json!({"id": 17, "pid": terminal.emulator.id(), "focused": false});

        let found = session_in_view(&fixture.ctx, &[window]);

        assert_eq!(found, Some(("17".to_owned(), file)));
    }
}
