//! Linked sessions with the hook set: the real launcher gives a stand-in `claude` its `--settings`,
//! and the stand-in runs the hook commands found there, as Claude Code runs them, so that they
//! run the real `event` command against a real board server.

use std::cell::Cell;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use board_core::lifeline::is_live;
use board_core::store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{
    LinkedWorld, Location, PATIENCE, Running, Terminal, report_dir, shell_quote, wait_for_line,
    wait_until,
};

/// The variables a session in a cage does not get from the launcher.
const BOARD_VARIABLES: [&str; 4] = [
    "SESSION_BOARD_PORT",
    "SESSION_BOARD_STATE",
    "SESSION_BOARD_RUNTIME_DIR",
    "SESSION_BOARD_PROJECTS_DIR",
];

/// The shell function both stand-ins run their hooks with: the commands of one order in turn,
/// each through `sh -c` with its own hook input. A hook has to end successfully and without a
/// word.
const RUN_HOOKS: &str = "\
run_hooks() {\n\
  for command in \"$dir/$1\".*.command; do\n\
    [ -e \"$command\" ] || continue\n\
    sh -c \"$(cat \"$command\")\" <\"${command%.command}.input\" >>\"$dir/output\" 2>&1 ||\n\
      printf 'order %s failed\\n' \"$1\" >>\"$dir/output\"\n\
  done\n\
}\n";

/// The same with the commands of one order running side by side, as Claude Code runs the hooks of
/// one event. Each is started as a simple command, so that no shell named `claude` stays between
/// the program and its hook.
const RUN_HOOKS_AT_ONCE: &str = "\
run_hooks_at_once() {\n\
  running=\n\
  for command in \"$dir/$1\".*.command; do\n\
    [ -e \"$command\" ] || continue\n\
    sh -c \"$(cat \"$command\")\" <\"${command%.command}.input\" >>\"$dir/output\" 2>&1 &\n\
    running=\"$running $!\"\n\
  done\n\
  for pid in $running; do\n\
    wait \"$pid\" || printf 'order %s failed\\n' \"$1\" >>\"$dir/output\"\n\
  done\n\
}\n";

/// A board whose sessions are launched with the whole hook set, from a checkout the hook commands
/// can name.
pub fn hooked_world() -> LinkedWorld {
    hooked_world_with(&[])
}

/// A [`hooked_world`] whose board server has `env`, as [`LinkedWorld::with_env`] gives it.
pub fn hooked_world_with(env: &[(&str, &str)]) -> LinkedWorld {
    let mut world = LinkedWorld::with_env(env);
    let binary = world.board.checkout().join(".bin/session-board");
    world.sandbox.run_binary(binary);
    world.sandbox.choose_hook_set("whole");
    world
}

/// The recorded hook input called `name`.
pub fn hook_sample(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/hook_inputs")
        .join(format!("{name}.json"));
    serde_json::from_slice(&fs::read(path).expect("a sample")).expect("a JSON sample")
}

/// `input` as the subagent `agent_id` gets it.
pub fn by_agent(mut input: Value, agent_id: &str) -> Value {
    input["agent_id"] = json!(agent_id);
    input
}

/// Who runs the hooks of an order, and how.
#[derive(Clone, Copy)]
enum Runner {
    /// The session's own program, one hook after the other.
    Program,
    /// The session's own program, all hooks side by side.
    AtOnce,
    /// A `claude` the program starts.
    Nested,
}

/// A hook command and the input it gets.
struct Hook {
    command: String,
    input: Value,
}

/// A session whose program runs the hooks it was given when told to.
pub struct HookedSession<'a> {
    pub sid: String,
    world: &'a LinkedWorld,
    /// Where the stand-in takes its orders' files from and reports to.
    dir: TempDir,
    /// The `hooks` of the `--settings` the program was started with.
    hooks: Value,
    orders: Cell<u32>,
    terminal: Terminal,
    launcher: Running,
}

impl<'a> HookedSession<'a> {
    /// Launches the session `name`. Nothing is reported to the board until a hook runs.
    pub fn launch(world: &'a LinkedWorld, name: &str, location: Location) -> Self {
        let dir = report_dir();
        stand_ins(world, dir.path());
        let (terminal, launcher) = world.start(name, location, world.board.home(), &[], true);
        let args = dir.path().join("args");
        wait_until(|| args.exists(), PATIENCE, "the program to start");
        let args = fs::read_to_string(args).expect("the arguments");
        let settings = args
            .split_terminator('\0')
            .skip_while(|&argument| argument != "--settings")
            .nth(1)
            .expect("the program is given --settings");
        let mut settings: Value = serde_json::from_str(settings).expect("the settings are JSON");
        Self {
            sid: format!("{:08x}-9b1d-4e6a-8c3f-2a7d5e0b4c19", std::process::id()),
            world,
            hooks: settings["hooks"].take(),
            dir,
            orders: Cell::new(0),
            terminal,
            launcher,
        }
    }

    /// The names of the `SESSION_BOARD_*` variables in the program's environment.
    pub fn board_variables(&self) -> Vec<String> {
        fs::read_to_string(self.dir.path().join("environment"))
            .expect("the environment")
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(name, _)| name.starts_with("SESSION_BOARD_"))
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    /// Whether any entry of the session's hook set hears `input`.
    pub fn hears(&self, input: &Value) -> bool {
        !self.commands_for(input).is_empty()
    }

    /// Runs the session's hooks for `input`, and returns once they have ended.
    pub fn fire(&self, input: Value) {
        self.fire_for(input, &self.sid);
    }

    /// Runs the session's hooks for `input` under the session id `sid`, as a hook does that was
    /// started before the program changed its id.
    pub fn fire_for(&self, input: Value, sid: &str) {
        self.order(Runner::Program, self.hooks_for(input, sid));
    }

    /// Runs the hooks for all of `inputs` side by side, and returns once they have ended.
    pub fn fire_at_once(&self, inputs: Vec<Value>) {
        let hooks = inputs
            .into_iter()
            .flat_map(|input| self.hooks_for(input, &self.sid))
            .collect();
        self.order(Runner::AtOnce, hooks);
    }

    /// Runs the hooks for `input` with `register` beside them, as a session of an installed board
    /// does when it starts. Only for a session on the host, where the command finds the board by
    /// the variables of the program.
    pub fn fire_with_register(&self, input: Value) {
        let mut hooks = self.hooks_for(input.clone(), &self.sid);
        let binary = self.world.board.checkout().join(".bin/session-board");
        hooks.push(Hook {
            command: format!("{} register >/dev/null 2>&1 || true", shell_quote(&binary)),
            input: with_sid(input, &self.sid),
        });
        self.order(Runner::AtOnce, hooks);
    }

    /// Runs the same hooks for `input` as a `claude` of session `sid` that the program started.
    pub fn fire_nested(&self, input: Value, sid: &str) {
        self.order(Runner::Nested, self.hooks_for(input, sid));
    }

    /// Fires the start of the session, which links it, and waits for its lifeline to hold.
    pub fn start(&self) {
        self.fire(hook_sample("SessionStart--startup"));
        wait_until(|| self.has_lifeline(), PATIENCE, "the session's lifeline");
    }

    /// Waits until the program was typed `line`, which is no order to it. Its first word is not
    /// looked at.
    pub fn wait_until_typed(&self, line: &str) {
        let (_, rest) = line.split_once(' ').expect("a line of several words");
        wait_for_line(&self.dir.path().join("done"), rest);
    }

    /// Ends the program, and returns once the launcher and the session's lifeline have ended.
    pub fn quit(mut self) {
        self.terminal.write(b"quit\r");
        assert_eq!(self.launcher.wait().code(), Some(0));
        wait_until(
            || !self.has_lifeline(),
            PATIENCE,
            "the session's lifeline to end",
        );
    }

    fn has_lifeline(&self) -> bool {
        let file = Store::new(self.world.board.state()).lifeline_file(&self.sid);
        is_live(&file).expect("the lifeline is probed")
    }

    /// The hooks that hear `input` in session `sid`.
    fn hooks_for(&self, input: Value, sid: &str) -> Vec<Hook> {
        let input = with_sid(input, sid);
        let commands = self.commands_for(&input);
        assert_eq!(commands.len(), 1, "one entry hears {input}");
        commands
            .into_iter()
            .map(|command| Hook {
                command: command.to_owned(),
                input: input.clone(),
            })
            .collect()
    }

    fn order(&self, runner: Runner, hooks: Vec<Hook>) {
        let order = self.orders.get() + 1;
        self.orders.set(order);
        for (number, hook) in hooks.into_iter().enumerate() {
            let file = |suffix: &str| self.dir.path().join(format!("{order}.{number}.{suffix}"));
            fs::write(file("input"), hook.input.to_string()).expect("the hook input");
            fs::write(file("command"), hook.command).expect("a hook command");
        }
        let who = match runner {
            Runner::Program => "own",
            Runner::AtOnce => "together",
            Runner::Nested => "nested",
        };
        self.terminal.write(format!("{who} {order}\r").as_bytes());
        wait_for_line(&self.dir.path().join("done"), &order.to_string());
        let printed = fs::read_to_string(self.dir.path().join("output")).unwrap_or_default();
        assert_eq!(printed, "", "a hook said something or failed");
    }

    /// The commands of the entries that Claude Code would run for `input`.
    fn commands_for(&self, input: &Value) -> Vec<&str> {
        let event = input["hook_event_name"].as_str().expect("an event name");
        self.hooks[event]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|group| match group["matcher"].as_str() {
                None => true,
                Some(matcher) => matcher.split('|').any(|tool| input["tool_name"] == tool),
            })
            .flat_map(|group| group["hooks"].as_array().expect("the hooks of an entry"))
            .filter(|hook| match hook["if"].as_str() {
                None => true,
                Some(condition) => input["tool_input"]["command"]
                    .as_str()
                    .is_some_and(|command| matches_condition(condition, command)),
            })
            .map(|hook| hook["command"].as_str().expect("a command"))
            .collect()
    }
}

/// Whether `command` matches the permission rule `condition`, of the form `Bash(<command> *)`.
/// A leading `*/` lets the program be given by a path.
fn matches_condition(condition: &str, command: &str) -> bool {
    let pattern = condition
        .strip_prefix("Bash(")
        .and_then(|rest| rest.strip_suffix(" *)"))
        .expect("a condition on a Bash command");
    let (wanted, command) = match pattern.strip_prefix("*/") {
        Some(wanted) => {
            let program = command.split(' ').next().unwrap_or_default();
            let Some(slash) = program.rfind('/') else {
                return false;
            };
            (wanted, &command[slash + 1..])
        }
        None => (pattern, command),
    };
    command
        .strip_prefix(wanted)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

fn with_sid(mut input: Value, sid: &str) -> Value {
    input["session_id"] = json!(sid);
    input
}

/// Writes the programs of a hooked session: a `claude` that records what it was started with and
/// then does what it is told on its standard input, the `claude` it can start itself, and a
/// `claude-cage` that runs `claude` as agent-cage does, without the board's variables.
fn stand_ins(world: &LinkedWorld, dir: &Path) {
    let quoted = shell_quote(dir);
    let nested: PathBuf = dir.join("nested/claude");
    fs::create_dir(dir.join("nested")).expect("a directory for the nested claude");
    fs::write(
        &nested,
        format!("#!/bin/sh\ndir={quoted}\n{RUN_HOOKS}run_hooks \"$1\"\n"),
    )
    .expect("the nested claude");
    fs::set_permissions(&nested, Permissions::from_mode(0o755)).expect("it is runnable");
    world.sandbox.stand_in(
        "claude",
        &format!(
            "#!/bin/sh\n\
             dir={quoted}\n\
             {RUN_HOOKS}\
             {RUN_HOOKS_AT_ONCE}\
             env >\"$dir/environment\"\n\
             printf '%s\\000' \"$@\" >\"$dir/args.part\"\n\
             mv \"$dir/args.part\" \"$dir/args\"\n\
             while read -r who order; do\n\
               case $who in\n\
                 own) run_hooks \"$order\" ;;\n\
                 together) run_hooks_at_once \"$order\" ;;\n\
                 nested) \"$dir/nested/claude\" \"$order\" ;;\n\
                 quit) exit 0 ;;\n\
               esac\n\
               printf '%s\\n' \"$order\" >>\"$dir/done\"\n\
             done\n"
        ),
    );
    // The wrapper stays, and the process id it gives the cage is its own. A cage's process tree
    // ends at its container, so `claude` is detached from whatever runs the tests, which may
    // itself be a `claude`; the wrapper waits until nothing holds the pipe to `cat`.
    world.sandbox.stand_in(
        "claude-cage",
        &format!(
            "#!/bin/sh\n\
             unset {}\n\
             {{ AGENT_CAGE=1 AGENT_CAGE_HOST_PID=$$ setsid -f claude \"$@\" 3>&1 >&4 | cat; }} 4>&1\n",
            BOARD_VARIABLES.join(" ")
        ),
    );
}
