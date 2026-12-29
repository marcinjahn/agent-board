//! Linked sessions that fire their hooks: the real launcher gives a stand-in `claude` its
//! `--settings`, and the stand-in runs the hook commands found there, as Claude Code runs them, so
//! that they run the real `event` command against a real board server.

use std::cell::Cell;
use std::fs::{self, OpenOptions, Permissions};
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use board_core::lifeline::is_live;
use board_core::store::Store;
use rustix::process::Signal;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{
    LaunchedArguments, LinkedWorld, Location, PATIENCE, Running, Terminal, report_dir, shell_quote,
    wait_for_line, wait_until,
};
use crate::common::{self, Output};

/// What stands around a prompt that is typed with bracketed paste on: a paste, then Enter.
const PASTE_START: &str = "\u{1b}[200~";
const PASTE_END_AND_ENTER: &str = "\u{1b}[201~\r";

/// How much longer than it may take a test looks for input that is not there, to tell late input
/// from lost input.
const LATE_INPUT_WAIT: Duration = Duration::from_secs(15);
/// How much of a long text a failure message shows before and from the place it is about.
const SHOWN_BEFORE: usize = 40;
const SHOWN_FROM: usize = 120;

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

/// The shell function that runs the script of one order and keeps all it leaves.
const OBSERVE: &str = "\
observe() {\n\
  sh -c \"$(cat \"$dir/$1.script\")\" <\"$dir/$1.stdin\" >\"$dir/$1.stdout\" 2>\"$dir/$1.stderr\"\n\
  printf '%s' \"$?\" >\"$dir/$1.status\"\n\
}\n";

/// A board for sessions that fire their hooks.
pub fn hooked_world() -> LinkedWorld {
    hooked_world_with(&[])
}

/// A [`hooked_world`] whose board server has `env`, as [`LinkedWorld::with_env`] gives it.
pub fn hooked_world_with(env: &[(&str, &str)]) -> LinkedWorld {
    LinkedWorld::with_env(env)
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
    /// The `hooks` of the `--settings` the program was started with, `null` without them.
    hooks: Value,
    orders: Cell<u32>,
    /// How many of the bytes typed into the program the test has taken.
    taken: Cell<usize>,
    /// The terminal the session was launched on, which stays attached to it.
    pub terminal: Terminal,
    launcher: Running,
}

impl<'a> HookedSession<'a> {
    /// Launches the session `name`. Nothing is reported to the board until a hook runs.
    pub fn launch(world: &'a LinkedWorld, name: &str, location: Location) -> Self {
        Self::launch_with(world, name, location, &[])
    }

    /// Like [`launch`](Self::launch), with `launch_args` behind the `--` of the launcher's own
    /// arguments. The session has the id that follows a `--resume` among them.
    pub fn launch_with(
        world: &'a LinkedWorld,
        name: &str,
        location: Location,
        launch_args: &[&str],
    ) -> Self {
        let dir = report_dir();
        stand_ins(world, dir.path());
        let (terminal, launcher) = world.start(name, location, world.board.home(), launch_args);
        let args = dir.path().join("args");
        wait_until(|| args.exists(), PATIENCE, "the program to start");
        terminal.wait_for(READY.as_bytes());
        let args: Vec<String> = fs::read_to_string(args)
            .expect("the arguments")
            .split_terminator('\0')
            .map(str::to_owned)
            .collect();
        let LaunchedArguments { own, mut settings } =
            LaunchedArguments::of(location, &args).expect("the program is given the hook set");
        let hooks = settings["hooks"].take();
        let resumed = own
            .iter()
            .position(|argument| argument == "--resume")
            .map(|option| own[option + 1].clone());
        Self {
            sid: resumed.unwrap_or_else(|| {
                format!("{:08x}-9b1d-4e6a-8c3f-2a7d5e0b4c19", std::process::id())
            }),
            world,
            hooks,
            dir,
            orders: Cell::new(0),
            taken: Cell::new(0),
            terminal,
            launcher,
        }
    }

    /// Whether the program's own environment leads to the board, by its state or its port.
    pub fn environment_names_the_board(&self) -> bool {
        Path::new(&self.variable("AGENT_BOARD_STATE")) == self.world.board.state()
            || self.variable("AGENT_BOARD_PORT") == self.world.board.port.to_string()
    }

    /// The value the variable `name` has in the program's own environment.
    pub fn variable(&self, name: &str) -> String {
        fs::read_to_string(self.dir.path().join("environment"))
            .expect("the environment")
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("the program has no {name}"))
            .to_owned()
    }

    /// Everything typed into the program's terminal so far, byte for byte.
    pub fn typed(&self) -> String {
        let bytes = fs::read(self.dir.path().join("input")).unwrap_or_default();
        String::from_utf8(bytes).expect("UTF-8 input")
    }

    /// Waits for the next prompt typed into the program, and returns its text: what follows the
    /// prompts taken before has to be one paste and Enter. Taking it runs no hook, so a prompt
    /// that is not [submitted](Self::submit) is one the program swallowed.
    pub fn next_prompt(&self) -> String {
        let taken = self.taken.get();
        let mut typed = String::new();
        wait_until(
            || {
                typed = self.typed();
                typed[taken..].contains(PASTE_END_AND_ENTER)
            },
            PATIENCE,
            "a prompt to be typed",
        );
        let (prompt, _) = typed[taken..]
            .strip_prefix(PASTE_START)
            .and_then(|rest| rest.split_once(PASTE_END_AND_ENTER))
            .unwrap_or_else(|| panic!("not one paste and Enter: {:?}", &typed[taken..]));
        self.taken
            .set(taken + PASTE_START.len() + prompt.len() + PASTE_END_AND_ENTER.len());
        prompt.to_owned()
    }

    /// Waits until `expected` follows what was taken before, byte for byte, and takes it.
    pub fn expect_typed(&self, expected: &str) {
        self.expect_typed_within(expected, PATIENCE);
    }

    /// Like [`expect_typed`](Self::expect_typed), for input that may take longer than
    /// [`PATIENCE`]. A failure says whether the input was late or is missing.
    pub fn expect_typed_within(&self, expected: &str, patience: Duration) {
        let taken = self.taken.get();
        let all_came = || self.typed().len() >= taken + expected.len();
        let started = Instant::now();
        let in_time = common::wait_until(patience, all_came);
        if !in_time {
            common::wait_until(LATE_INPUT_WAIT, all_came);
        }
        let waited = started.elapsed();
        let typed = self.typed();
        let typed = &typed[taken..];
        let differs_at = expected
            .bytes()
            .zip(typed.bytes())
            .take_while(|(expected, typed)| expected == typed)
            .count();
        assert!(
            differs_at == expected.len(),
            "the input is missing: {} of {} bytes came in {waited:?}, and the typed text first \
             differs at byte {differs_at}: expected {}, typed {}",
            typed.len(),
            expected.len(),
            excerpt(expected, differs_at),
            excerpt(typed, differs_at),
        );
        assert!(
            in_time,
            "the input was late: it was typed after {waited:?}, not within {patience:?}: {}",
            excerpt(expected, 0),
        );
        self.taken.set(taken + expected.len());
    }

    /// Runs the hooks of a submitted prompt that reads `prompt`.
    pub fn submit(&self, prompt: &str) {
        self.fire(submitted(prompt));
    }

    /// Asserts that nothing was typed after what was taken so far.
    pub fn assert_nothing_more_typed(&self) {
        assert_eq!(&self.typed()[self.taken.get()..], "");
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

    /// Runs the same hooks for `input` as a `claude` of session `sid` that the program started.
    pub fn fire_nested(&self, input: Value, sid: &str) {
        self.order(Runner::Nested, self.hooks_for(input, sid));
    }

    /// Fires the start of the session, which links it, and waits for its lifeline to hold.
    pub fn start(&self) {
        self.fire(hook_sample("SessionStart--startup"));
        self.wait_for_lifeline();
    }

    /// Waits until the lifeline of the session holds. A hook that links the session starts it and
    /// does not wait for it, and until then the server takes the session for one that is not
    /// running.
    pub fn wait_for_lifeline(&self) {
        wait_until(|| self.has_lifeline(), PATIENCE, "the session's lifeline");
    }

    /// Makes the program print without pause until it ends.
    pub fn print_without_pause(&self) {
        self.tell("print");
        self.terminal.wait_for(b"more output");
    }

    /// Runs `during` while the session's session host is stopped, so that it answers nobody.
    pub fn while_silent(&self, during: impl FnOnce()) {
        self.launcher.signal(Signal::STOP);
        during();
        self.launcher.signal(Signal::CONT);
    }

    /// Ends the program and the session's lifeline, and returns once both and the launcher have
    /// ended.
    pub fn quit(mut self) {
        self.tell("quit");
        // Before the launcher: in a cage the wrapper it runs waits for the lifeline too.
        assert!(
            self.world.board.end_lifelines(&self.sid, PATIENCE),
            "the session still has a lifeline"
        );
        self.wait_for_the_end();
    }

    /// Ends the program, and returns once the launcher has ended and the session's lifeline, which
    /// notices by itself, at its next look.
    pub fn quit_and_leave_the_lifeline_to_notice(mut self) {
        assert!(self.has_lifeline(), "the session has no lifeline");
        self.tell("quit");
        self.wait_for_the_end();
    }

    fn wait_for_the_end(&mut self) {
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

    /// The commands of the entries for `event` that Claude Code waits for, in order.
    pub fn waited_for_commands(&self, event: &str) -> Vec<&str> {
        self.entries_of(event)
            .flat_map(hooks_of)
            .filter(|hook| hook["async"] != true)
            .map(command_of)
            .collect()
    }

    /// What `script` leaves when the program runs it through `sh -c` with `stdin`, as Claude Code
    /// runs a hook it waits for and a Bash command.
    pub fn observe(&self, script: &str, stdin: &str) -> Output {
        let order = self.next_order();
        let file = |suffix: &str| self.dir.path().join(format!("{order}.{suffix}"));
        fs::write(file("script"), script).expect("the script");
        fs::write(file("stdin"), stdin).expect("the standard input");
        self.carry_out("observed", order);
        let read = |suffix: &str| fs::read_to_string(file(suffix)).expect("what the script left");
        Output {
            code: Some(read("status").parse().expect("an exit status")),
            stdout: read("stdout"),
            stderr: read("stderr"),
        }
    }

    /// The hooks that report `input` in session `sid`.
    fn hooks_for(&self, input: Value, sid: &str) -> Vec<Hook> {
        let input = with_sid(input, sid);
        let commands = self.commands_for(&input);
        // The call of a further pull request command is heard by the entry that names it as well.
        assert!(!commands.is_empty(), "no entry hears {input}");
        commands
            .into_iter()
            .map(|command| Hook {
                command: command.to_owned(),
                input: input.clone(),
            })
            .collect()
    }

    fn order(&self, runner: Runner, hooks: Vec<Hook>) {
        let order = self.next_order();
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
        self.carry_out(who, order);
        let printed = fs::read_to_string(self.dir.path().join("output")).unwrap_or_default();
        assert_eq!(printed, "", "a hook said something or failed");
    }

    fn next_order(&self) -> u32 {
        let order = self.orders.get() + 1;
        self.orders.set(order);
        order
    }

    /// Has the program carry out `order` in the way `how` names, and returns once it has.
    fn carry_out(&self, how: &str, order: u32) {
        self.tell(&format!("{how} {order}"));
        wait_for_line(&self.dir.path().join("done"), &order.to_string());
    }

    /// Gives the program one line of its orders.
    fn tell(&self, line: &str) {
        // Opened for reading as well, a named pipe never waits for its other end.
        let mut orders = OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.dir.path().join("orders"))
            .expect("the pipe of the orders");
        writeln!(orders, "{line}").expect("an order is given");
    }

    fn entries_of(&self, event: &str) -> impl Iterator<Item = &Value> {
        self.hooks[event].as_array().into_iter().flatten()
    }

    /// The commands that report an event among those Claude Code would run for `input`.
    fn commands_for(&self, input: &Value) -> Vec<&str> {
        let event = input["hook_event_name"].as_str().expect("an event name");
        self.entries_of(event)
            .filter(|group| match group["matcher"].as_str() {
                None => true,
                Some(matcher) => matcher.split('|').any(|tool| input["tool_name"] == tool),
            })
            .flat_map(hooks_of)
            .filter(|hook| match hook["if"].as_str() {
                None => true,
                Some(condition) => input["tool_input"]["command"]
                    .as_str()
                    .is_some_and(|command| matches_condition(condition, command)),
            })
            .map(command_of)
            .filter(|command| command.contains(" event "))
            .collect()
    }
}

fn hooks_of(entry: &Value) -> &Vec<Value> {
    entry["hooks"].as_array().expect("the hooks of an entry")
}

fn command_of(hook: &Value) -> &str {
    hook["command"].as_str().expect("a command")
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

/// The hook input of a submitted prompt that reads `prompt`.
fn submitted(prompt: &str) -> Value {
    let mut input = hook_sample("UserPromptSubmit--plain");
    input["prompt"] = json!(prompt);
    input
}

fn with_sid(mut input: Value, sid: &str) -> Value {
    input["session_id"] = json!(sid);
    input
}

/// What the program shows once its terminal takes prompts.
const READY: &str = "READY";

/// Writes the programs of a hooked session: a `claude` that records what it was started with and
/// everything it is typed, and does what the lines of the pipe `orders` tell it; the `claude` it
/// can start itself; and a `claude-cage` that runs `claude` as agent-cage does, in an environment
/// that does not lead to the board.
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
    world.sandbox.stand_in_as_given(
        "claude",
        &format!(
            "#!/bin/sh\n\
             dir={quoted}\n\
             {RUN_HOOKS}\
             {RUN_HOOKS_AT_ONCE}\
             {OBSERVE}\
             env >\"$dir/environment\"\n\
             mkfifo \"$dir/orders\"\n\
             exec 5<&0 6<>\"$dir/orders\"\n\
             stty raw -echo\n\
             {{ cat >>\"$dir/input\"; printf 'quit\\n' >&6; }} <&5 3>&- &\n\
             exec 5<&-\n\
             printer=\n\
             printf '\\033[?2004h{READY}'\n\
             printf '%s\\000' \"$@\" >\"$dir/args.part\"\n\
             mv \"$dir/args.part\" \"$dir/args\"\n\
             while read -r who order <&6; do\n\
               case $who in\n\
                 print) while printf 'more output\\r\\n'; do :; done 6>&- 3>&- & printer=$! ;;\n\
                 own) run_hooks \"$order\" ;;\n\
                 together) run_hooks_at_once \"$order\" ;;\n\
                 observed) observe \"$order\" ;;\n\
                 nested) \"$dir/nested/claude\" \"$order\" ;;\n\
                 quit) [ -z \"$printer\" ] || kill \"$printer\"; exit 0 ;;\n\
               esac\n\
               printf '%s\\n' \"$order\" >>\"$dir/done\"\n\
             done\n"
        ),
    );
    let elsewhere = shell_quote(&dir.join("elsewhere"));
    let port = world
        .sandbox
        .env()
        .into_iter()
        .find_map(|(name, value)| (name == "AGENT_BOARD_PORT").then_some(value))
        .expect("the sandbox has a port")
        .into_string()
        .expect("a port is text");
    // The wrapper stays, and the process id it gives the cage is its own. A cage's process tree
    // ends at its container, so `claude` is detached from whatever runs the tests, which may
    // itself be a `claude`; the wrapper waits until nothing holds the pipe to `cat`.
    world.sandbox.stand_in_as_given(
        "claude-cage",
        &format!(
            "#!/bin/sh\n\
             export AGENT_BOARD_STATE={elsewhere}/state AGENT_BOARD_PORT={port}\n\
             export AGENT_BOARD_RUNTIME_DIR={elsewhere}/runtime\n\
             export AGENT_BOARD_PROJECTS_DIR={elsewhere}/projects\n\
             {{ AGENT_CAGE=1 AGENT_CAGE_HOST_PID=$$ setsid -f claude \"$@\" 3>&1 >&4 | cat; }} 4>&1\n"
        ),
    );
}

/// The part of `text` around the byte `at`, for a failure message.
fn excerpt(text: &str, at: usize) -> String {
    let from = at.saturating_sub(SHOWN_BEFORE);
    let to = text.len().min(at + SHOWN_FROM);
    format!(
        "{}\"{}\"{}",
        if from > 0 { "..." } else { "" },
        text.as_bytes()[from..to].escape_ascii(),
        if to < text.len() { "..." } else { "" },
    )
}
