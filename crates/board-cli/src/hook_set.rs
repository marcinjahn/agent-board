//! The hook set: the hook entries a launched session is given so that Claude Code reports its
//! session events to the board.

use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use board_core::config::{Endpoint, PORT, RUNTIME_DIR_VARIABLE, STATE};
use board_desktop::terminal::shell_quote;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use serde_json::{Map, Value, json};

use crate::env_file;

/// The name of the setting that chooses the hook set.
pub const SETTING_VARIABLE: &str = "SESSION_BOARD_HOOK_SET";

/// The capability a session with a hook set has.
pub(crate) const EVENTS_CAPABILITY: &str = "events";
/// Claude Code waits for an `Interrupt` hook even when it is `async`, so it gets a short limit.
const INTERRUPT_TIMEOUT_SECONDS: u32 = 3;

/// Which hook set the launcher gives a session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HookSetting {
    /// Every entry.
    #[default]
    Whole,
    /// Every entry but the one run before each `Bash` and `Agent` call.
    WithoutCalls,
    /// No hook set.
    None,
}

/// A value of [`SETTING_VARIABLE`] that names no hook set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{SETTING_VARIABLE} is not one of whole, without-calls and none")]
pub struct UnknownHookSetting;

impl HookSetting {
    /// The events the hook set has entries for, one for each entry.
    pub fn events(self) -> impl Iterator<Item = &'static str> {
        self.entries().map(|entry| entry.event)
    }

    fn entries(self) -> impl Iterator<Item = &'static Entry> {
        ENTRIES.iter().filter(move |entry| match self {
            Self::Whole => true,
            Self::WithoutCalls => !entry.before_calls,
            Self::None => false,
        })
    }
}

impl FromStr for HookSetting {
    type Err = UnknownHookSetting;

    /// An empty value is the default, like an unset one.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "" | "whole" => Ok(Self::Whole),
            "without-calls" => Ok(Self::WithoutCalls),
            "none" => Ok(Self::None),
            _ => Err(UnknownHookSetting),
        }
    }
}

/// Why the environment file gives no hook set.
#[derive(Debug, thiserror::Error)]
pub enum HookSettingError {
    #[error("cannot read {}: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Unknown(#[from] UnknownHookSetting),
}

/// The hook set chosen by [`SETTING_VARIABLE`] in the board's environment file `env_file`. The
/// default when the file or the setting is not there.
///
/// # Errors
///
/// Fails when the file cannot be read or the value names no hook set.
pub fn read_setting(env_file: &Path) -> Result<HookSetting, HookSettingError> {
    let value = env_file::value(env_file, SETTING_VARIABLE).map_err(|source| {
        HookSettingError::Unreadable {
            path: env_file.to_path_buf(),
            source,
        }
    })?;
    Ok(value
        .map(|value| value.parse())
        .transpose()?
        .unwrap_or_default())
}

/// Where the hooks of a session run.
#[derive(Debug, Clone, Copy)]
pub enum HookPlace<'a> {
    Host,
    /// A cage, which the board's variables do not reach, so the command carries them.
    Cage {
        endpoint: &'a Endpoint,
        /// The directory of the launcher's own control sockets.
        sockets: &'a SocketDirectory,
    },
}

/// The shell command of every entry of a session's hook set: it posts a session event through
/// `session_board` and never fails or prints.
#[must_use]
pub fn hook_command(session_board: &Path, session: &SessionName, place: HookPlace<'_>) -> String {
    let environment = match place {
        HookPlace::Host => String::new(),
        HookPlace::Cage { endpoint, sockets } => {
            let sockets = sockets.path();
            let runtime_dir = sockets.parent().unwrap_or(sockets);
            format!(
                "{PORT}={} {STATE}={} {RUNTIME_DIR_VARIABLE}={} ",
                shell_quote(&endpoint.port.to_string()),
                quote_path(&endpoint.state_dir),
                quote_path(runtime_dir),
            )
        }
    };
    format!(
        "{environment}{} event {} >/dev/null 2>&1 || true",
        quote_path(session_board),
        shell_quote(session.as_str()),
    )
}

fn quote_path(path: &Path) -> String {
    shell_quote(&path.to_string_lossy())
}

/// One entry of the hook set.
struct Entry {
    event: &'static str,
    matcher: Option<&'static str>,
    /// The permission rule a call has to match for the hook to run.
    condition: Option<&'static str>,
    timeout_seconds: Option<u32>,
    /// Whether the entry runs before every call of a tool that is used all the time.
    before_calls: bool,
}

impl Entry {
    const fn of(event: &'static str) -> Self {
        Self {
            event,
            matcher: None,
            condition: None,
            timeout_seconds: None,
            before_calls: false,
        }
    }

    const fn matching(self, matcher: &'static str) -> Self {
        Self {
            matcher: Some(matcher),
            ..self
        }
    }

    const fn only_if(self, condition: &'static str) -> Self {
        Self {
            condition: Some(condition),
            ..self
        }
    }

    const fn with_timeout(self, seconds: u32) -> Self {
        Self {
            timeout_seconds: Some(seconds),
            ..self
        }
    }

    const fn before_calls(self) -> Self {
        Self {
            before_calls: true,
            ..self
        }
    }

    /// The entry as Claude Code's settings hold it. The hook is in the shell form, because the
    /// exec form prints its failures in the terminal.
    fn group(&self, command: &str) -> Value {
        let mut hook = json!({"type": "command", "command": command, "async": true});
        if let Some(seconds) = self.timeout_seconds {
            hook["timeout"] = seconds.into();
        }
        if let Some(condition) = self.condition {
            hook["if"] = condition.into();
        }
        let mut group = Map::new();
        if let Some(matcher) = self.matcher {
            group.insert("matcher".to_owned(), matcher.into());
        }
        group.insert("hooks".to_owned(), Value::Array(vec![hook]));
        Value::Object(group)
    }
}

const CREATE_PULL_REQUEST: &str = "Bash(gh pr create *)";
const WAITING_TOOLS: &str = "AskUserQuestion|ExitPlanMode";

const ENTRIES: [Entry; 16] = [
    Entry::of("SessionStart"),
    Entry::of("UserPromptSubmit"),
    Entry::of("Stop"),
    Entry::of("StopFailure"),
    Entry::of("SessionEnd"),
    Entry::of("PermissionRequest"),
    Entry::of("Notification"),
    Entry::of("TaskCreated"),
    Entry::of("TaskCompleted"),
    Entry::of("SubagentStop"),
    Entry::of("Interrupt").with_timeout(INTERRUPT_TIMEOUT_SECONDS),
    Entry::of("PreToolUse")
        .matching("Bash|Agent")
        .before_calls(),
    Entry::of("PreToolUse").matching(WAITING_TOOLS),
    Entry::of("PostToolUse").matching(WAITING_TOOLS),
    Entry::of("PostToolUse")
        .matching("Bash")
        .only_if(CREATE_PULL_REQUEST),
    Entry::of("PostToolUseFailure")
        .matching("Bash")
        .only_if(CREATE_PULL_REQUEST),
];

/// The hook entries of one session, by event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookSet {
    events: Map<String, Value>,
}

impl HookSet {
    /// The hook set `setting` chooses, each entry running `command`, or `None` when the setting
    /// gives no hook set.
    #[must_use]
    pub fn new(setting: HookSetting, command: &str) -> Option<Self> {
        if setting == HookSetting::None {
            return None;
        }
        let mut events = Map::new();
        for entry in setting.entries() {
            if let Value::Array(groups) = events
                .entry(entry.event)
                .or_insert_with(|| Value::Array(Vec::new()))
            {
                groups.push(entry.group(command));
            }
        }
        Some(Self { events })
    }

    /// The entries of each event, as the `hooks` object of Claude Code's settings holds them.
    #[must_use]
    pub fn events(&self) -> &Map<String, Value> {
        &self.events
    }

    /// Settings that hold the hook set and nothing else.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({"hooks": self.events})
    }

    /// The names of what a session with this hook set can do.
    #[must_use]
    pub fn capability_names(&self) -> &'static [&'static str] {
        &[EVENTS_CAPABILITY]
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    const SESSION_BOARD: &str = "/opt/board/bin/session-board";

    fn session() -> SessionName {
        "work-1".parse().unwrap()
    }

    fn endpoint() -> Endpoint {
        Endpoint {
            state_dir: "/home/user/.claude/session-board".into(),
            port: 7500,
        }
    }

    fn sockets() -> SocketDirectory {
        SocketDirectory::new("/run/user/1000/session-board".into())
    }

    fn host_command() -> String {
        hook_command(Path::new(SESSION_BOARD), &session(), HookPlace::Host)
    }

    fn cage_command() -> String {
        hook_command(
            Path::new(SESSION_BOARD),
            &session(),
            HookPlace::Cage {
                endpoint: &endpoint(),
                sockets: &sockets(),
            },
        )
    }

    fn pretty(setting: HookSetting, command: &str) -> String {
        let hooks = HookSet::new(setting, command).unwrap();
        serde_json::to_string_pretty(&hooks.to_json()).unwrap()
    }

    fn all_hooks(hooks: &HookSet) -> Vec<(&str, &Map<String, Value>)> {
        hooks
            .events()
            .iter()
            .flat_map(|(event, groups)| {
                groups
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|group| group["hooks"].as_array().unwrap())
                    .map(move |hook| (event.as_str(), hook.as_object().unwrap()))
            })
            .collect()
    }

    #[test]
    fn the_whole_hook_set_of_a_host() {
        insta::assert_snapshot!(pretty(HookSetting::Whole, &host_command()));
    }

    #[test]
    fn the_whole_hook_set_of_a_cage() {
        insta::assert_snapshot!(pretty(HookSetting::Whole, &cage_command()));
    }

    #[test]
    fn the_middle_value_leaves_out_only_the_entry_before_every_call() {
        let command = host_command();
        let mut expected = HookSet::new(HookSetting::Whole, &command)
            .unwrap()
            .to_json();
        let before_tools = expected["hooks"]["PreToolUse"].as_array_mut().unwrap();
        assert_eq!(before_tools.remove(0)["matcher"], "Bash|Agent");

        let without_calls = HookSet::new(HookSetting::WithoutCalls, &command).unwrap();

        assert_eq!(without_calls.to_json().to_string(), expected.to_string());
    }

    #[test]
    fn a_hook_set_gives_the_events_capability_and_none_gives_no_hook_set() {
        for setting in [HookSetting::Whole, HookSetting::WithoutCalls] {
            let hooks = HookSet::new(setting, "true").unwrap();

            assert_eq!(hooks.capability_names(), ["events"], "{setting:?}");
        }
        assert_eq!(HookSet::new(HookSetting::None, "true"), None);
    }

    #[test]
    fn only_interrupt_has_a_timeout() {
        let hooks = HookSet::new(HookSetting::Whole, "true").unwrap();

        let timeouts: Vec<(&str, &Value)> = all_hooks(&hooks)
            .into_iter()
            .filter_map(|(event, hook)| hook.get("timeout").map(|timeout| (event, timeout)))
            .collect();

        assert_eq!(timeouts, [("Interrupt", &json!(3))]);
    }

    #[test]
    fn every_hook_is_asynchronous_and_in_the_shell_form() {
        let hooks = HookSet::new(HookSetting::Whole, "true").unwrap();

        for (event, hook) in all_hooks(&hooks) {
            assert_eq!(hook["type"], "command", "{event}");
            assert_eq!(hook["async"], true, "{event}");
            assert!(!hook.contains_key("args"), "{event}");
        }
    }

    #[test]
    fn a_shell_runs_a_launcher_whose_path_has_a_space_and_a_quote() {
        let scratch = tempfile::tempdir().unwrap();
        let checkout = scratch.path().join("it's a checkout");
        std::fs::create_dir(&checkout).unwrap();
        let launcher = checkout.join("session-board");
        std::os::unix::fs::symlink("/bin/sh", &launcher).unwrap();
        // The stand-in is `sh`, so it reads the script named after its first argument.
        std::fs::write(
            scratch.path().join("event"),
            "printf '%s|%s' \"$1\" \"$SESSION_BOARD_STATE\" > ran\n",
        )
        .unwrap();
        let endpoint = Endpoint {
            state_dir: scratch.path().join("state of 'mine'"),
            port: 7500,
        };
        let command = hook_command(
            &launcher,
            &session(),
            HookPlace::Cage {
                endpoint: &endpoint,
                sockets: &sockets(),
            },
        );

        let status = Command::new("/bin/sh")
            .args(["-c", &command])
            .current_dir(scratch.path())
            .status()
            .unwrap();

        assert!(status.success());
        let ran = std::fs::read_to_string(scratch.path().join("ran")).unwrap();
        assert_eq!(ran, format!("work-1|{}", endpoint.state_dir.display()));
    }

    #[test]
    fn the_setting_has_three_values_and_is_whole_when_empty() {
        for (value, setting) in [
            ("", HookSetting::Whole),
            ("whole", HookSetting::Whole),
            ("without-calls", HookSetting::WithoutCalls),
            ("none", HookSetting::None),
        ] {
            assert_eq!(value.parse(), Ok(setting), "{value:?}");
        }
        assert_eq!(HookSetting::default(), HookSetting::Whole);
        assert_eq!("all".parse::<HookSetting>(), Err(UnknownHookSetting));
    }

    fn setting_of(text: &str) -> Result<HookSetting, HookSettingError> {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("session-board.env");
        std::fs::write(&path, text).unwrap();
        read_setting(&path)
    }

    #[test]
    fn the_setting_is_read_from_the_environment_file() {
        for (text, setting) in [
            ("SESSION_BOARD_HOOK_SET=whole\n", HookSetting::Whole),
            (
                "SESSION_BOARD_HOOK_SET=without-calls\n",
                HookSetting::WithoutCalls,
            ),
            ("SESSION_BOARD_HOOK_SET=none\n", HookSetting::None),
            ("SESSION_BOARD_HOOK_SET=\"none\"\n", HookSetting::None),
            (
                "SESSION_BOARD_HOOK_SET='without-calls'\n",
                HookSetting::WithoutCalls,
            ),
            ("SESSION_BOARD_HOOK_SET=\n", HookSetting::Whole),
            ("SESSION_BOARD_PORT=1\n", HookSetting::Whole),
            ("#SESSION_BOARD_HOOK_SET=none\n", HookSetting::Whole),
            (
                "SESSION_BOARD_HOOK_SET=none\nSESSION_BOARD_HOOK_SET=without-calls\n",
                HookSetting::WithoutCalls,
            ),
        ] {
            assert_eq!(setting_of(text).unwrap(), setting, "{text:?}");
        }
    }

    #[test]
    fn a_missing_environment_file_gives_the_whole_hook_set() {
        let scratch = tempfile::tempdir().unwrap();

        let setting = read_setting(&scratch.path().join("session-board.env"));

        assert_eq!(setting.unwrap(), HookSetting::Whole);
    }

    #[test]
    fn an_unknown_value_gives_no_setting() {
        let error = setting_of("SESSION_BOARD_HOOK_SET=all\n").unwrap_err();

        assert!(matches!(error, HookSettingError::Unknown(_)), "{error}");
    }

    #[test]
    fn an_unreadable_environment_file_gives_no_setting() {
        let scratch = tempfile::tempdir().unwrap();

        // A directory cannot be read as a file, whoever runs the test.
        let error = read_setting(scratch.path()).unwrap_err();

        assert!(
            matches!(&error, HookSettingError::Unreadable { path, .. } if path == scratch.path()),
            "{error}"
        );
    }
}
