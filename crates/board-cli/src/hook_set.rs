//! The hook set: the hook entries a launched session is given so that Claude Code reports its
//! session events to the board and gives the session its start note.

use std::path::Path;

use board_core::config::{Endpoint, PORT, RUNTIME_DIR_VARIABLE, STATE};
use board_desktop::terminal::shell_quote;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use serde_json::{Map, Value, json};

use crate::pr_commands::PrCommands;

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
    pub fn new(agent_board: &Path, session: &SessionName, place: HookPlace<'_>) -> Self {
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
            launcher: format!("{environment}{}", quote_path(agent_board)),
            session: shell_quote(session.as_str()),
        }
    }

    /// The command that posts a session event and prints nothing.
    #[must_use]
    pub fn plain(&self) -> String {
        self.event_with("")
    }

    /// The command that posts the start of a session, whose standard output tells the user why
    /// the board refused the session's registration.
    #[must_use]
    pub fn start(&self) -> String {
        let Self { launcher, session } = self;
        format!("{launcher} event {session} 2>/dev/null || true")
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
            Runs::StartEvent => self.start(),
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
    StartEvent,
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

/// The entries every launched session is given. The further pull request commands of the user add
/// theirs behind them, for the same events.
const ENTRIES: [Entry<'static>; 18] = [
    // A session's first prompt must not overtake its registration, and what a hook that is not
    // waited for still has to do at the end of a session may be lost with it.
    Entry::of("SessionStart")
        .running(Runs::StartEvent)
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
    Entry::of("PreToolUse").matching("Bash|Agent"),
    Entry::of("PreToolUse").matching(WAITING_TOOLS),
    Entry::of("PostToolUse").matching(WAITING_TOOLS),
    Entry::of("PostToolUse")
        .matching("Bash")
        .only_if(CREATE_PULL_REQUEST),
    Entry::of("PostToolUseFailure")
        .matching("Bash")
        .only_if(CREATE_PULL_REQUEST),
    Entry::of("PostToolBatch"),
];

/// The events a hook set has entries for, some of them more than once.
pub fn hooked_events() -> impl Iterator<Item = &'static str> {
    ENTRIES.iter().map(|entry| entry.event)
}

/// The hook entries of one session, by event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookSet {
    events: Map<String, Value>,
}

impl HookSet {
    /// Every entry, and entries for each of `pr_commands` besides, whose commands `command` gives.
    #[must_use]
    pub fn new(command: &HookCommand, pr_commands: &PrCommands) -> Self {
        let mut hooks = Self { events: Map::new() };
        for entry in &ENTRIES {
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
        hooks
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
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    const AGENT_BOARD: &str = "/opt/board/bin/agent-board";

    fn session() -> SessionName {
        "work-1".parse().unwrap()
    }

    fn endpoint() -> Endpoint {
        Endpoint {
            state_dir: "/home/user/.claude/agent-board".into(),
            port: 7500,
        }
    }

    fn sockets() -> SocketDirectory {
        SocketDirectory::new("/run/user/1000/agent-board".into())
    }

    fn host_command() -> HookCommand {
        HookCommand::new(Path::new(AGENT_BOARD), &session(), HookPlace::Host)
    }

    fn cage_command() -> HookCommand {
        HookCommand::new(
            Path::new(AGENT_BOARD),
            &session(),
            HookPlace::Cage {
                endpoint: &endpoint(),
                sockets: &sockets(),
            },
        )
    }

    fn hook_set(command: &HookCommand) -> HookSet {
        HookSet::new(command, &PrCommands::default())
    }

    fn pretty(command: &HookCommand) -> String {
        serde_json::to_string_pretty(&hook_set(command).to_json()).unwrap()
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
        insta::assert_snapshot!(pretty(&host_command()));
    }

    #[test]
    fn the_whole_hook_set_of_a_cage() {
        insta::assert_snapshot!(pretty(&cage_command()));
    }

    #[test]
    fn a_hook_set_takes_deliveries() {
        assert!(hook_set(&host_command()).takes_deliveries());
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
            let plain = command.plain();
            let create_pr = command.naming("create-pr");
            let hub = command.naming("hub pull-request");

            let hooks = HookSet::new(&command, &further);

            for event in AFTER_A_CALL {
                assert_eq!(
                    bash_entries(&hooks, event),
                    [
                        (CREATE_PULL_REQUEST, plain.as_str()),
                        ("Bash(*/create-pr *)", create_pr.as_str()),
                        ("Bash(hub pull-request *)", hub.as_str()),
                    ],
                    "{event}"
                );
            }
            assert_eq!(all_hooks(&hooks).len(), ENTRIES.len() + 4);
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
        let hooks = hook_set(&host_command());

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
            let hooks = hook_set(&command);
            let mut waited_for = Vec::new();

            for (event, hook) in all_hooks(&hooks) {
                assert_eq!(hook["type"], "command", "{event}");
                assert!(!hook.contains_key("args"), "{event}");
                match hook.get("async") {
                    Some(value) => assert_eq!(value, true, "{event}"),
                    None => waited_for.push((event, hook["command"].as_str().unwrap())),
                }
            }

            let start = command.start();
            let start_note = command.start_note();
            let plain = command.plain();
            assert_eq!(
                waited_for,
                [
                    ("SessionStart", start.as_str()),
                    ("SessionStart", start_note.as_str()),
                    ("SessionEnd", plain.as_str()),
                ]
            );
        }
    }

    #[test]
    fn of_the_events_only_a_sessions_start_keeps_its_output() {
        for command in [host_command(), cage_command()] {
            let start = command.start();
            let start_note = command.start_note();
            let hooks = HookSet::new(&command, &pr_commands("Bash(create-pr *)"));

            let keeping: Vec<(&str, &str)> = all_hooks(&hooks)
                .into_iter()
                .map(|(event, hook)| (event, hook["command"].as_str().unwrap()))
                .filter(|(_, run)| !run.ends_with(" >/dev/null 2>&1 || true"))
                .collect();

            assert_eq!(
                keeping,
                [
                    ("SessionStart", start.as_str()),
                    ("SessionStart", start_note.as_str()),
                ]
            );
            let plain = command.plain();
            assert_eq!(plain.replace(" >/dev/null 2>&1", " 2>/dev/null"), start);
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
        let launcher = checkout.join("agent-board");
        std::os::unix::fs::symlink("/bin/sh", &launcher).unwrap();
        // The stand-in is `sh`, so it reads the script named after its first argument.
        for command in ["event", "start-note"] {
            std::fs::write(
                scratch.path().join(command),
                "printf '%s|%s|%s|%s' \"$#\" \"$1\" \"$2\" \"$AGENT_BOARD_STATE\" > ran\n",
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
            (command.start(), format!("1|work-1||{state}")),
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
}
