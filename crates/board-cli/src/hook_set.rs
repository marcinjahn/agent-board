//! The hook set: the hook entries a launched session is given so that Claude Code reports its
//! session events to the board and gives the session its start note.

use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use board_core::config::{Endpoint, PORT, RUNTIME_DIR_VARIABLE, STATE};
use board_desktop::terminal::shell_quote;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use serde_json::{Map, Value, json};

use crate::env_file;
use crate::pr_commands::PrCommands;

/// The name of the setting that chooses the hook set.
pub const SETTING_VARIABLE: &str = "SESSION_BOARD_HOOK_SET";

/// The capability a session with a hook set has.
pub(crate) const EVENTS_CAPABILITY: &str = "events";
/// The capability a session has whose hook set reports further commands.
pub(crate) const PR_COMMANDS_CAPABILITY: &str = "pr-commands";
/// The capability a session has that the board can type the user's input into.
pub(crate) const TYPING_CAPABILITY: &str = "typing";
/// The capability a session has whose hook set gives it the start note.
pub(crate) const START_NOTE_CAPABILITY: &str = "start-note";
/// The event that reports a prompt, and with it that a typed input arrived.
const SUBMITTED_PROMPT: &str = "UserPromptSubmit";
/// Claude Code waits for an `Interrupt` hook even when it is `async`, so it gets a short limit.
const INTERRUPT_TIMEOUT_SECONDS: u32 = 3;
/// How long a session's start may wait for its registration report and its event.
const START_TIMEOUT_SECONDS: u32 = 10;
/// How long a session's end may wait for its lifeline to end and for its event.
const END_TIMEOUT_SECONDS: u32 = 10;
/// How long a session's start may wait for its start note.
const START_NOTE_TIMEOUT_SECONDS: u32 = 10;

/// Which hook set the launcher gives a session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HookSetting {
    /// Every entry.
    #[default]
    Whole,
    /// Every entry but those run at every step of a turn: before each `Bash` and `Agent` call and
    /// after each batch of calls.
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

    fn entries(self) -> impl Iterator<Item = &'static Entry<'static>> {
        ENTRIES.iter().filter(move |entry| match self {
            Self::Whole => true,
            Self::WithoutCalls => !entry.at_every_step,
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

/// The shell commands of the entries of a session's hook set. None of them ever fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookCommand {
    /// The launcher, behind the variables the command carries.
    launcher: String,
    /// The session's name.
    session: String,
}

impl HookCommand {
    #[must_use]
    pub fn new(session_board: &Path, session: &SessionName, place: HookPlace<'_>) -> Self {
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
        Self {
            launcher: format!("{environment}{}", quote_path(session_board)),
            session: shell_quote(session.as_str()),
        }
    }

    /// The command that posts a session event and prints nothing.
    #[must_use]
    pub fn plain(&self) -> String {
        self.event_with("")
    }

    /// The [`plain`](Self::plain) command for the calls of a further command, which it names so
    /// that the event tells a call of it from one the entry's condition let through by mistake.
    #[must_use]
    pub fn naming(&self, command: &str) -> String {
        self.event_with(&format!(" {}", shell_quote(command)))
    }

    fn event_with(&self, arguments: &str) -> String {
        let Self { launcher, session } = self;
        format!("{launcher} event {session}{arguments} >/dev/null 2>&1 || true")
    }

    /// The command whose standard output gives the session its start note.
    #[must_use]
    pub fn start_note(&self) -> String {
        format!("{} start-note 2>/dev/null || true", self.launcher)
    }

    fn running(&self, runs: Runs<'_>) -> String {
        match runs {
            Runs::Event => self.plain(),
            Runs::EventNaming(command) => self.naming(command),
            Runs::StartNote => self.start_note(),
        }
    }
}

fn quote_path(path: &Path) -> String {
    shell_quote(&path.to_string_lossy())
}

/// Which command of a [`HookCommand`] an entry runs.
#[derive(Debug, Clone, Copy)]
enum Runs<'a> {
    Event,
    EventNaming(&'a str),
    StartNote,
}

/// One entry of the hook set.
struct Entry<'a> {
    event: &'static str,
    matcher: Option<&'static str>,
    /// The permission rule a call has to match for the hook to run.
    condition: Option<&'a str>,
    timeout_seconds: Option<u32>,
    /// Whether the entry runs all the time while a session works, rather than now and then.
    at_every_step: bool,
    runs: Runs<'a>,
    /// Whether Claude Code waits for the hook and reads what it prints, if anything.
    waited_for: bool,
}

impl<'a> Entry<'a> {
    const fn of(event: &'static str) -> Self {
        Self {
            event,
            matcher: None,
            condition: None,
            timeout_seconds: None,
            at_every_step: false,
            runs: Runs::Event,
            waited_for: false,
        }
    }

    const fn matching(self, matcher: &'static str) -> Self {
        Self {
            matcher: Some(matcher),
            ..self
        }
    }

    const fn only_if(self, condition: &'a str) -> Self {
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

    const fn at_every_step(self) -> Self {
        Self {
            at_every_step: true,
            ..self
        }
    }

    const fn running(self, runs: Runs<'a>) -> Self {
        Self { runs, ..self }
    }

    const fn waited_for(self) -> Self {
        Self {
            waited_for: true,
            ..self
        }
    }

    /// The entry as Claude Code's settings hold it. The hook is in the shell form, because the
    /// exec form prints its failures in the terminal.
    fn group(&self, command: &HookCommand) -> Value {
        let mut hook = json!({"type": "command", "command": command.running(self.runs)});
        if !self.waited_for {
            hook["async"] = true.into();
        }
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
/// The events that follow a call, whether it succeeded or not.
const AFTER_A_CALL: [&str; 2] = ["PostToolUse", "PostToolUseFailure"];

const ENTRIES: [Entry<'static>; 18] = [
    // A session's first prompt must not overtake its registration, and what a hook that is not
    // waited for still has to do at the end of a session may be lost with it.
    Entry::of("SessionStart")
        .waited_for()
        .with_timeout(START_TIMEOUT_SECONDS),
    Entry::of("SessionStart")
        .running(Runs::StartNote)
        .waited_for()
        .with_timeout(START_NOTE_TIMEOUT_SECONDS),
    Entry::of(SUBMITTED_PROMPT),
    Entry::of("Stop"),
    Entry::of("StopFailure"),
    Entry::of("SessionEnd")
        .waited_for()
        .with_timeout(END_TIMEOUT_SECONDS),
    Entry::of("PermissionRequest"),
    Entry::of("Notification"),
    Entry::of("TaskCreated"),
    Entry::of("TaskCompleted"),
    Entry::of("SubagentStop"),
    Entry::of("Interrupt").with_timeout(INTERRUPT_TIMEOUT_SECONDS),
    Entry::of("PreToolUse")
        .matching("Bash|Agent")
        .at_every_step(),
    Entry::of("PreToolUse").matching(WAITING_TOOLS),
    Entry::of("PostToolUse").matching(WAITING_TOOLS),
    Entry::of("PostToolUse")
        .matching("Bash")
        .only_if(CREATE_PULL_REQUEST),
    Entry::of("PostToolUseFailure")
        .matching("Bash")
        .only_if(CREATE_PULL_REQUEST),
    Entry::of("PostToolBatch").at_every_step(),
];

/// The hook entries of one session, by event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookSet {
    events: Map<String, Value>,
    reports_pr_commands: bool,
}

impl HookSet {
    /// The hook set `setting` chooses, with entries for each of `pr_commands` besides, whose
    /// commands `command` gives, or `None` when the setting gives no hook set.
    #[must_use]
    pub fn new(
        setting: HookSetting,
        command: &HookCommand,
        pr_commands: &PrCommands,
    ) -> Option<Self> {
        if setting == HookSetting::None {
            return None;
        }
        let mut hooks = Self {
            events: Map::new(),
            reports_pr_commands: !pr_commands.is_empty(),
        };
        for entry in setting.entries() {
            hooks.add(entry, command);
        }
        for further in pr_commands.iter() {
            for event in AFTER_A_CALL {
                let entry = Entry::of(event)
                    .matching("Bash")
                    .only_if(further.pattern())
                    .running(Runs::EventNaming(further.command()));
                hooks.add(&entry, command);
            }
        }
        Some(hooks)
    }

    fn add(&mut self, entry: &Entry<'_>, command: &HookCommand) {
        if let Value::Array(groups) = self
            .events
            .entry(entry.event)
            .or_insert_with(|| Value::Array(Vec::new()))
        {
            groups.push(entry.group(command));
        }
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

    /// Whether the board may type inputs into a session with this hook set, which takes the
    /// entry that reports their arrival.
    #[must_use]
    pub fn takes_deliveries(&self) -> bool {
        self.events.contains_key(SUBMITTED_PROMPT)
    }

    /// The names of what a session with this hook set can do.
    #[must_use]
    pub fn capability_names(&self) -> Vec<&'static str> {
        [
            Some(EVENTS_CAPABILITY),
            self.reports_pr_commands.then_some(PR_COMMANDS_CAPABILITY),
            self.takes_deliveries().then_some(TYPING_CAPABILITY),
            Some(START_NOTE_CAPABILITY),
        ]
        .into_iter()
        .flatten()
        .collect()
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

    fn host_command() -> HookCommand {
        HookCommand::new(Path::new(SESSION_BOARD), &session(), HookPlace::Host)
    }

    fn cage_command() -> HookCommand {
        HookCommand::new(
            Path::new(SESSION_BOARD),
            &session(),
            HookPlace::Cage {
                endpoint: &endpoint(),
                sockets: &sockets(),
            },
        )
    }

    fn hook_set(setting: HookSetting) -> Option<HookSet> {
        HookSet::new(setting, &host_command(), &PrCommands::default())
    }

    fn pretty(setting: HookSetting, command: &HookCommand) -> String {
        let hooks = HookSet::new(setting, command, &PrCommands::default()).unwrap();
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
    fn the_middle_value_leaves_out_only_the_entries_of_every_step() {
        let mut expected = hook_set(HookSetting::Whole).unwrap().to_json();
        let before_tools = expected["hooks"]["PreToolUse"].as_array_mut().unwrap();
        assert_eq!(before_tools.remove(0)["matcher"], "Bash|Agent");
        let events = expected["hooks"].as_object_mut().unwrap();
        assert!(events.shift_remove("PostToolBatch").is_some());

        let without_calls = hook_set(HookSetting::WithoutCalls).unwrap();

        assert_eq!(without_calls.to_json().to_string(), expected.to_string());
    }

    #[test]
    fn a_hook_set_takes_deliveries_and_says_so_and_none_gives_no_hook_set() {
        for setting in [HookSetting::Whole, HookSetting::WithoutCalls] {
            let hooks = hook_set(setting).unwrap();

            assert!(hooks.takes_deliveries(), "{setting:?}");
            assert_eq!(
                hooks.capability_names(),
                ["events", "typing", "start-note"],
                "{setting:?}"
            );
        }
        assert_eq!(hook_set(HookSetting::None), None);
    }

    fn pr_commands(value: &str) -> PrCommands {
        value.parse().unwrap()
    }

    /// The `Bash` entries of `event`, each as its condition and its command.
    fn bash_entries<'a>(hooks: &'a HookSet, event: &str) -> Vec<(&'a str, &'a str)> {
        hooks.events()[event]
            .as_array()
            .unwrap()
            .iter()
            .filter(|group| group["matcher"] == "Bash")
            .map(|group| {
                let hook = &group["hooks"][0];
                (
                    hook["if"].as_str().unwrap(),
                    hook["command"].as_str().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn each_further_command_has_an_entry_after_a_call_and_after_a_failed_one() {
        let further =
            pr_commands("Bash(*/create-pr *), Bash(hub pull-request *), Bash(*/create-pr *)");
        for command in [host_command(), cage_command()] {
            for setting in [HookSetting::Whole, HookSetting::WithoutCalls] {
                let plain = command.plain();
                let create_pr = command.naming("create-pr");
                let hub = command.naming("hub pull-request");

                let hooks = HookSet::new(setting, &command, &further).unwrap();

                for event in AFTER_A_CALL {
                    assert_eq!(
                        bash_entries(&hooks, event),
                        [
                            (CREATE_PULL_REQUEST, plain.as_str()),
                            ("Bash(*/create-pr *)", create_pr.as_str()),
                            ("Bash(hub pull-request *)", hub.as_str()),
                        ],
                        "{setting:?} {event}"
                    );
                }
                assert_eq!(
                    hooks.capability_names(),
                    ["events", "pr-commands", "typing", "start-note"]
                );
                assert_eq!(all_hooks(&hooks).len(), setting.events().count() + 4);
            }
            assert_eq!(HookSet::new(HookSetting::None, &command, &further), None);
        }
    }

    #[test]
    fn the_command_of_a_further_command_has_it_as_one_more_argument() {
        for command in [host_command(), cage_command()] {
            let plain = command.plain();
            let (call, redirections) = plain.split_once(" >").unwrap();

            assert!(call.ends_with(" event 'work-1'"), "{call}");
            assert_eq!(
                command.naming("create-pr"),
                format!("{call} 'create-pr' >{redirections}")
            );
        }
    }

    #[test]
    fn every_hook_claude_code_waits_for_has_a_timeout() {
        let hooks = hook_set(HookSetting::Whole).unwrap();

        let timeouts: Vec<(&str, &Value)> = all_hooks(&hooks)
            .into_iter()
            .filter_map(|(event, hook)| hook.get("timeout").map(|timeout| (event, timeout)))
            .collect();

        assert_eq!(
            timeouts,
            [
                ("SessionStart", &json!(10)),
                ("SessionStart", &json!(10)),
                ("SessionEnd", &json!(10)),
                ("Interrupt", &json!(3)),
            ]
        );
    }

    #[test]
    fn only_the_hooks_of_a_sessions_start_and_end_are_waited_for_and_all_are_in_the_shell_form() {
        for command in [host_command(), cage_command()] {
            for setting in [HookSetting::Whole, HookSetting::WithoutCalls] {
                let hooks = HookSet::new(setting, &command, &PrCommands::default()).unwrap();
                let mut waited_for = Vec::new();

                for (event, hook) in all_hooks(&hooks) {
                    assert_eq!(hook["type"], "command", "{event}");
                    assert!(!hook.contains_key("args"), "{event}");
                    match hook.get("async") {
                        Some(value) => assert_eq!(value, true, "{event}"),
                        None => waited_for.push((event, hook["command"].as_str().unwrap())),
                    }
                }

                let start_note = command.start_note();
                let plain = command.plain();
                assert_eq!(
                    waited_for,
                    [
                        ("SessionStart", plain.as_str()),
                        ("SessionStart", start_note.as_str()),
                        ("SessionEnd", plain.as_str()),
                    ]
                );
            }
        }
    }

    #[test]
    fn the_start_note_is_run_as_an_event_is_and_keeps_its_output() {
        for command in [host_command(), cage_command()] {
            let plain = command.plain();
            let (launcher, _) = plain.split_once(" event ").unwrap();

            assert_eq!(
                command.start_note(),
                format!("{launcher} start-note 2>/dev/null || true")
            );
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
        for command in ["event", "start-note"] {
            std::fs::write(
                scratch.path().join(command),
                "printf '%s|%s|%s|%s' \"$#\" \"$1\" \"$2\" \"$SESSION_BOARD_STATE\" > ran\n",
            )
            .unwrap();
        }
        let endpoint = Endpoint {
            state_dir: scratch.path().join("state of 'mine'"),
            port: 7500,
        };
        let command = HookCommand::new(
            &launcher,
            &session(),
            HookPlace::Cage {
                endpoint: &endpoint,
                sockets: &sockets(),
            },
        );

        let state = endpoint.state_dir.display();
        let further = r#"/opt/my scripts/it's "a" $HOME; `b`"#;
        for (command, expected) in [
            (command.plain(), format!("1|work-1||{state}")),
            (
                command.naming(further),
                format!("2|work-1|{further}|{state}"),
            ),
            (command.start_note(), format!("0|||{state}")),
        ] {
            let status = Command::new("/bin/sh")
                .args(["-c", &command])
                .current_dir(scratch.path())
                .status()
                .unwrap();

            assert!(status.success());
            let ran = std::fs::read_to_string(scratch.path().join("ran")).unwrap();
            assert_eq!(ran, expected);
        }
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
