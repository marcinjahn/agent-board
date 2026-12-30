//! A fake desktop for starting sessions through the board server: stand-ins for `systemctl`,
//! `systemd-run`, `umbriel` and the terminal `alacritty`, and a window manager in the test that
//! reads what the `umbriel` stand-in was asked and runs every spawned command on a real
//! pseudo-terminal, so that the real launcher hosts the session.
//!
//! The stand-ins live in the sandbox's stand-in directory, next to its `claude`, `claude-cage` and
//! `podman`, and that directory is all of the board server's `PATH` and all of the desktop's
//! `PATH`. Besides the stand-ins it holds only links to `dirname` and `readlink`, which the
//! checkout's `bin/agent-board` needs: a stand-in program a test writes for a started session
//! calls every other tool by its absolute path (`/bin/sleep`, not `sleep`).
//!
//! The `umbriel` stand-in answers as umbriel 1.1.0 does: `outputs`, `workspaces`, `windows` and
//! `focused-window` (each with `--json`) print bare JSON of the desktop as it is now; a `msg`
//! request that succeeds prints nothing; an error is exit status 1, nothing on standard output and
//! a line `error: ...` on standard error. Workspace ids (`ws-N`) are never reused, the workspaces
//! are listed newest first, so not sorted by index, and `windows[].workspace` is a workspace id.
//!
//! A desktop whose monitors are powered off answers as umbriel 1.1.0 does then
//! ([`Desktop::powered_off_as_recorded`]): a request to show a workspace is refused, as the
//! output or the position it names is unknown; a window is accepted for focus with no effect; and
//! a spawned command runs, its window on no workspace and no output. A window that had the focus
//! when the monitors went off keeps it ([`Desktop::keep_focus_in_the_dark`]): a spawned window
//! takes that focus over, and a focus request moves it to the window it names, lighting nothing.

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use board_desktop::umbriel::test_support::powered_off;
use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

use super::{
    LAUNCH_SIZE, PATIENCE, POLL, Sandbox, Terminal, link_launcher_tools, path_arg, shell_quote,
    temp_dir,
};
use crate::common::Board;

/// The output a new desktop has, which has the focus.
pub const FIRST_OUTPUT: &str = "DP-1";
/// The pid of a window a test adds: no process that a test starts has it.
const FOREIGN_PID: u32 = 4_194_000;
/// The `WAYLAND_DISPLAY` of the user manager's environment.
const WAYLAND_DISPLAY: &str = "wayland-test";
/// The `app_id` of every window.
const APP_ID: &str = "Alacritty";
/// The `TERM` the terminal stand-in gives the command it runs, as a terminal emulator does.
const TERMINAL_TERM: &str = "xterm-256color";

/// Files of the fixture, in its own directory, which is on no `PATH`.
const USER_ENVIRONMENT: &str = "user-environment";
const SYSTEMCTL_LOG: &str = "systemctl.log";
const SYSTEMCTL_FAILURE: &str = "systemctl-fail";
const SYSTEMD_RUN_LOG: &str = "systemd-run.log";
const UMBRIEL_LOG: &str = "umbriel.log";
const UMBRIEL_FAILURES: &str = "umbriel-fail";
const TERMINAL_RECORDS: &str = "terminal";
const FOCUSED_WINDOW: &str = "focused-window";
/// The outputs that are powered off, one name a line.
const DARK_OUTPUTS: &str = "dark-outputs";
/// Not empty while every enabled output is powered off.
const SCREENS_OFF: &str = "screens-off";
/// There while a request to start a command is not answered.
const SPAWNS_UNANSWERED: &str = "spawns-unanswered";

/// What `workspace-switch` does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Switching {
    /// It shows the workspace on its output and gives that output the focus, as umbriel does.
    #[default]
    MovesFocus,
    /// It shows the workspace, but the focus stays on the output that had it.
    KeepsFocus,
    /// It succeeds and changes nothing.
    Ignored,
}

/// Where the window of a spawned command opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum WindowOpening {
    /// On the workspace the focused output showed when the spawn was asked for.
    #[default]
    Focused,
    /// On the workspace with this id.
    On(String),
    /// Nowhere: the command runs, but no window appears.
    Never,
}

/// How one spawned command is run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spawning {
    pub window: WindowOpening,
    /// How long after the command started its window appears.
    pub delay: Duration,
    /// Runs the command with its standard streams on nothing instead of a pseudo-terminal, which
    /// makes the launcher fail on its own.
    pub without_terminal: bool,
}

/// One call of the `umbriel` stand-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmbrielCall {
    /// Its arguments.
    pub words: Vec<String>,
    /// The exit status it answered with.
    pub status: i32,
}

/// One run of the terminal stand-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCall {
    pub pid: u32,
    /// Its arguments, `-e` included.
    pub words: Vec<String>,
}

/// A command the desktop ran for a `spawn` or a `systemd-run`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnedProcess {
    pub pid: u32,
    pub command: Vec<String>,
    pub on_terminal: bool,
}

/// An output of the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopOutput {
    pub name: String,
    /// The monitor's identity, umbriel's `config_name`; left out of the listing when `None`.
    pub config_name: Option<String>,
    pub enabled: bool,
    pub focused: bool,
    /// The id of the workspace it shows.
    pub active_workspace: String,
    /// Whether the monitor is powered on; left out of the listing when `None`, as an umbriel
    /// that does not report it does.
    pub powered: Option<bool>,
    /// What else a recorded output reported, listed unchanged.
    details: Map<String, Value>,
}

impl DesktopOutput {
    /// Whether the output is enabled and its monitor is powered off.
    fn dark(&self) -> bool {
        self.enabled && self.powered == Some(false)
    }

    fn recorded(entry: &Value) -> Self {
        let mut details = entry.as_object().expect("a recorded output").clone();
        let mut text = |key: &str| {
            details
                .remove(key)
                .and_then(|value| value.as_str().map(str::to_owned))
        };
        let name = text("name").expect("a recorded output has a name");
        let config_name = text("config_name");
        let active_workspace =
            text("active_workspace").expect("a recorded output shows a workspace");
        let mut flag = |key: &str| details.remove(key).and_then(|value| value.as_bool());
        let enabled = flag("enabled").expect("a recorded output says whether it is enabled");
        let focused = flag("focused").expect("a recorded output says whether it is focused");
        let powered = flag("powered");
        Self {
            name,
            config_name,
            enabled,
            focused,
            active_workspace,
            powered,
            details,
        }
    }
}

/// A workspace of the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopWorkspace {
    pub id: String,
    /// 1-based, per output.
    pub index: u32,
    pub output: String,
    /// The window that has the focus on this workspace when it is shown.
    pub focused_window: Option<String>,
}

/// A window of the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopWindow {
    pub id: String,
    pub pid: u32,
    pub app_id: String,
    /// The id of its workspace.
    pub workspace: String,
    pub output: String,
}

/// The stand-in desktop: the sandbox whose stand-in directory holds the desktop's programs, the
/// fixture's own files, and the window manager running in the background.
///
/// Every process the desktop started is killed, with its process group, by its pid when the
/// desktop is dropped.
pub struct Desktop {
    pub sandbox: Sandbox,
    files: TempDir,
    world: Arc<Mutex<World>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Desktop {
    /// A desktop with one output, [`FIRST_OUTPUT`], which has the focus and shows its only
    /// workspace, `ws-1`, empty; nothing is held and nothing fails. The user manager's
    /// environment is `PATH` (the stand-in directory), `WAYLAND_DISPLAY`, `UMBRIEL_SOCKET` (a
    /// path in the fixture's directory, never a real socket), `HOME`,
    /// `AGENT_BOARD_RUNTIME_DIR`, `AGENT_BOARD_PROJECTS_DIR` and `AGENT_BOARD_PRIVATE_DIR` of
    /// the sandbox, and the sandbox's `AGENT_BOARD_STATE` and unused `AGENT_BOARD_PORT`, so
    /// nothing a started session runs reaches a board in use.
    pub fn new() -> Self {
        let mut model = Model::default();
        model.add_output(FIRST_OUTPUT);
        Self::with_model(model)
    }

    /// The desktop as umbriel 1.1.0 reported it with both monitors powered off by idle: `eDP-1` and
    /// `DP-3`, neither focused, showing `ws-1` and `ws-15`, and the user's two windows, which
    /// run no process of the test. As in [`Desktop::new`], nothing is held and nothing fails, and
    /// the user manager's environment is the same.
    pub fn powered_off_as_recorded() -> Self {
        Self::with_model(Model::recorded(
            powered_off::OUTPUTS,
            powered_off::WORKSPACES,
            powered_off::WINDOWS,
        ))
    }

    fn with_model(model: Model) -> Self {
        let sandbox = Sandbox::new();
        let files = temp_dir();
        for directory in [UMBRIEL_FAILURES, TERMINAL_RECORDS] {
            fs::create_dir(files.path().join(directory)).expect("a fixture directory");
        }
        write_stand_ins(&sandbox, files.path());
        let environment = default_environment(&sandbox, files.path());
        let world = World {
            files: files.path().to_owned(),
            trampoline: sandbox.binary.clone(),
            model,
            environment,
            switching: Switching::default(),
            plans: VecDeque::new(),
            held: false,
            queued: VecDeque::new(),
            pending: Vec::new(),
            spawned: Vec::new(),
            umbriel_handled: 0,
            systemd_run_handled: 0,
        };
        world.write_environment();
        world.write_model();
        let world = Arc::new(Mutex::new(world));
        let stop = Arc::new(AtomicBool::new(false));
        let worker = {
            let world = Arc::clone(&world);
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("desktop".into())
                .spawn(move || run_window_manager(&world, &stop))
                .expect("the desktop starts")
        };
        Self {
            sandbox,
            files,
            world,
            stop,
            worker: Some(worker),
        }
    }

    /// The directory of the stand-ins: all of the server's and of the desktop's `PATH`.
    pub fn stand_ins(&self) -> &Path {
        self.sandbox.stand_ins.path()
    }

    /// The variables for [`Board::serving_with`]: `PATH` (the stand-in directory only) and the
    /// sandbox's `AGENT_BOARD_RUNTIME_DIR`. The server never gets `WAYLAND_DISPLAY`, `DISPLAY`
    /// or `UMBRIEL_SOCKET`: it learns about the desktop from the user manager's environment.
    pub fn server_env(&self) -> Vec<(String, String)> {
        vec![
            ("PATH".to_owned(), path_arg(self.stand_ins()).to_owned()),
            (
                "AGENT_BOARD_RUNTIME_DIR".to_owned(),
                path_arg(&self.runtime_dir()).to_owned(),
            ),
        ]
    }

    /// A board serving with [`Desktop::server_env`] and `settings` (such as
    /// `AGENT_BOARD_TERMINAL`) on top. The user manager's environment is pointed at the board's
    /// state directory and port, so that a started session that reports itself reaches it.
    pub fn serve_board(&self, settings: &[(&str, &str)]) -> Board {
        let env = self.server_env();
        let mut all: Vec<(&str, &str)> = env
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        all.extend_from_slice(settings);
        let board = Board::serving_with(&all);
        self.set_variable("AGENT_BOARD_STATE", path_arg(board.state()));
        self.set_variable("AGENT_BOARD_PORT", &board.port.to_string());
        board
    }

    fn runtime_dir(&self) -> PathBuf {
        self.sandbox.runtime.path().to_owned()
    }

    /// Sets `name` in the user manager's environment, which the server reads at every start.
    pub fn set_variable(&self, name: &str, value: &str) {
        let mut world = self.world();
        match world
            .environment
            .iter_mut()
            .find(|(known, _)| known == name)
        {
            Some((_, known)) => value.clone_into(known),
            None => world.environment.push((name.to_owned(), value.to_owned())),
        }
        world.write_environment();
    }

    /// Removes `name` from the user manager's environment.
    pub fn remove_variable(&self, name: &str) {
        let mut world = self.world();
        world.environment.retain(|(known, _)| known != name);
        world.write_environment();
    }

    /// Makes `systemctl --user show-environment` fail with `status` and `stderr`.
    pub fn fail_user_environment(&self, status: i32, stderr: &str) {
        write_failure(&self.files.path().join(SYSTEMCTL_FAILURE), status, stderr);
    }

    /// Makes every later call of the `umbriel` subcommand `command` fail with `status` and
    /// `stderr`. `command` is the query (`outputs`, `workspaces`, `windows`, `focused-window`) or
    /// `msg` followed by the request (`msg workspace-switch`, `msg spawn`, `msg window-focus`). A
    /// failed request changes nothing.
    pub fn fail_umbriel(&self, command: &str, status: i32, stderr: &str) {
        write_failure(&self.umbriel_failure(command), status, stderr);
    }

    /// Makes every later call of the `umbriel` query `command` print `not json` and succeed: a
    /// reply that cannot be read.
    pub fn garble_umbriel(&self, command: &str) {
        write_atomically(
            &self.umbriel_failure(command).with_extension("garbled"),
            b"",
        );
    }

    /// Lets the `umbriel` subcommand `command` answer again, as it does when it neither fails nor
    /// prints garbage.
    pub fn stop_failing_umbriel(&self, command: &str) {
        let base = self.umbriel_failure(command);
        for extension in ["status", "stderr", "garbled"] {
            let _ = fs::remove_file(base.with_extension(extension));
        }
    }

    fn umbriel_failure(&self, command: &str) -> PathBuf {
        self.files
            .path()
            .join(UMBRIEL_FAILURES)
            .join(command.split_whitespace().collect::<Vec<_>>().join("-"))
    }

    /// Adds an enabled output with one empty workspace, which it shows. The first output of a
    /// desktop has the focus, the others do not. The `n`-th output of a desktop has the identity
    /// `Test Vendor Monitor 000n`.
    pub fn add_output(&self, name: &str) {
        self.change(|model| model.add_output(name));
    }

    /// The identity of `name`, `None` for an output that reports none.
    pub fn output_identity(&self, name: &str) -> Option<String> {
        self.world().model.output(name).config_name.clone()
    }

    /// Gives `name` the identity `identity`, or none.
    pub fn set_output_identity(&self, name: &str, identity: Option<&str>) {
        self.change(|model| model.output_mut(name).config_name = identity.map(str::to_owned));
    }

    pub fn set_output_enabled(&self, name: &str, enabled: bool) {
        self.change(|model| model.output_mut(name).enabled = enabled);
    }

    /// Says whether the monitor of `name` is powered on, or, with `None`, nothing about it.
    pub fn set_output_powered(&self, name: &str, powered: Option<bool>) {
        self.change(|model| model.output_mut(name).powered = powered);
    }

    /// Powers every output off, as idle does, which leaves none with the focus.
    pub fn power_off(&self) {
        self.change(|model| {
            for output in &mut model.outputs {
                output.powered = Some(false);
                output.focused = false;
            }
        });
    }

    /// Lets `window` keep the focus while the monitors are off, as the window does that had it
    /// when they went off.
    pub fn keep_focus_in_the_dark(&self, window: &str) {
        self.change(|model| model.kept_focus = Some(window.to_owned()));
    }

    /// Gives `name` the focus, which takes it from every other output.
    pub fn focus_output(&self, name: &str) {
        self.change(|model| model.focus_output(name));
    }

    /// Shows the workspace `index` on `output`, without moving the focus.
    pub fn show_workspace(&self, output: &str, index: u32) {
        self.change(|model| {
            assert!(
                model.switch(output, index, false),
                "{output} has no workspace {index}"
            );
        });
    }

    /// Opens a window with [`FOREIGN_PID`] on the workspace `output` shows, which keeps the
    /// workspaces dynamic, and returns its id. The window gets the focus of its workspace.
    pub fn add_window(&self, output: &str) -> String {
        self.change(|model| {
            let workspace = model.output(output).active_workspace.clone();
            model.add_window(&workspace, FOREIGN_PID)
        })
    }

    /// Opens a window of `pid` on the workspace with the id `workspace`, and returns its id.
    pub fn add_window_on(&self, workspace: &str, pid: u32) -> String {
        self.change(|model| model.add_window(workspace, pid))
    }

    /// The id of the workspace `index` of `output`.
    pub fn workspace_id(&self, output: &str, index: u32) -> String {
        self.world()
            .model
            .workspaces
            .iter()
            .find(|workspace| workspace.output == output && workspace.index == index)
            .unwrap_or_else(|| panic!("{output} has no workspace {index}"))
            .id
            .clone()
    }

    pub fn set_switching(&self, switching: Switching) {
        self.world().switching = switching;
    }

    /// How the next spawned command is run; later calls plan the spawns after it. A spawn with no
    /// plan left is run the default way.
    pub fn next_spawn(&self, spawning: Spawning) {
        self.world().plans.push_back(spawning);
    }

    /// Keeps every later spawn waiting, unrun, until [`Desktop::release_spawns`].
    pub fn hold_spawns(&self) {
        self.world().held = true;
    }

    /// Runs the held spawns and stops holding.
    pub fn release_spawns(&self) {
        self.world().held = false;
    }

    /// Has the desktop take every later request to start a command, the window manager's `spawn`
    /// and the user manager's `systemd-run`, as ever and then not answer it, until
    /// [`Desktop::answer_spawns`].
    pub fn leave_spawns_unanswered(&self) {
        write_atomically(&self.files.path().join(SPAWNS_UNANSWERED), b"");
    }

    /// Answers the later requests to start a command again.
    pub fn answer_spawns(&self) {
        fs::remove_file(self.files.path().join(SPAWNS_UNANSWERED))
            .expect("spawns are left unanswered");
    }

    pub fn outputs(&self) -> Vec<DesktopOutput> {
        self.settled().model.outputs.clone()
    }

    pub fn workspaces(&self) -> Vec<DesktopWorkspace> {
        self.settled().model.workspaces.clone()
    }

    pub fn windows(&self) -> Vec<DesktopWindow> {
        self.settled().model.windows.clone()
    }

    /// The id of the window that has the keyboard.
    pub fn focused_window(&self) -> Option<String> {
        self.settled()
            .model
            .keyboard_focus()
            .map(|window| window.id.clone())
    }

    /// Every call of the `umbriel` stand-in so far, queries included.
    pub fn umbriel_calls(&self) -> Vec<UmbrielCall> {
        read_records(&self.files.path().join(UMBRIEL_LOG), 1)
            .into_iter()
            .map(|(status, words)| UmbrielCall {
                words,
                status: parse_status(&status),
            })
            .collect()
    }

    /// The `umbriel msg` requests so far, each without its `msg`, failed ones included.
    pub fn umbriel_requests(&self) -> Vec<Vec<String>> {
        self.umbriel_calls()
            .into_iter()
            .filter(|call| call.words.first().map(String::as_str) == Some("msg"))
            .map(|call| call.words[1..].to_vec())
            .collect()
    }

    /// The arguments of every `systemd-run` call so far.
    pub fn systemd_run_calls(&self) -> Vec<Vec<String>> {
        read_records(&self.files.path().join(SYSTEMD_RUN_LOG), 0)
            .into_iter()
            .map(|(_, words)| words)
            .collect()
    }

    /// The arguments of every `systemctl` call so far.
    pub fn systemctl_calls(&self) -> Vec<Vec<String>> {
        read_records(&self.files.path().join(SYSTEMCTL_LOG), 0)
            .into_iter()
            .map(|(_, words)| words)
            .collect()
    }

    /// Every run of the terminal stand-in so far, by pid.
    pub fn terminal_calls(&self) -> Vec<TerminalCall> {
        let directory = self.files.path().join(TERMINAL_RECORDS);
        let mut calls: Vec<TerminalCall> = fs::read_dir(&directory)
            .expect("the terminal's records")
            .map(|entry| {
                let path = entry.expect("a terminal record").path();
                TerminalCall {
                    pid: path
                        .file_name()
                        .and_then(OsStr::to_str)
                        .and_then(|name| name.parse().ok())
                        .expect("a record named by a pid"),
                    words: split_words(&fs::read(&path).expect("a terminal record")),
                }
            })
            .collect();
        calls.sort_by_key(|call| call.pid);
        calls
    }

    /// Every command the desktop has run, in the order it ran them.
    pub fn spawned(&self) -> Vec<SpawnedProcess> {
        self.world()
            .spawned
            .iter()
            .map(|spawned| SpawnedProcess {
                pid: spawned.pid,
                command: spawned.command.clone(),
                on_terminal: spawned.terminal.is_some(),
            })
            .collect()
    }

    /// Waits until the desktop has run `count` commands, and returns them.
    pub fn wait_for_spawns(&self, count: usize) -> Vec<SpawnedProcess> {
        super::wait_until(
            || self.world().spawned.len() >= count,
            PATIENCE,
            &format!("{count} spawned commands"),
        );
        self.spawned()
    }

    /// Hangs up the terminal of the spawned command `pid`, as closing its window does, and waits
    /// until the command has ended. [`Self::windows`] still lists the window.
    pub fn close_terminal(&self, pid: u32) {
        let group = Pid::from_raw(pid.cast_signed()).expect("a process ID above 0");
        kill_process_group(group, Signal::HUP).expect("the command runs");
        super::wait_until(
            || self.has_ended(pid),
            PATIENCE,
            "the window's command to end",
        );
    }

    /// Whether the spawned command `pid` has ended.
    pub fn has_ended(&self, pid: u32) -> bool {
        self.world()
            .spawned
            .iter_mut()
            .find(|spawned| spawned.pid == pid)
            .is_some_and(|spawned| matches!(spawned.child.try_wait(), Ok(Some(_))))
    }

    /// Everything the pseudo-terminal of the spawned command `pid` has shown.
    pub fn spawned_output(&self, pid: u32) -> Vec<u8> {
        self.world()
            .spawned
            .iter()
            .find(|spawned| spawned.pid == pid)
            .and_then(|spawned| spawned.terminal.as_ref())
            .unwrap_or_else(|| panic!("no command {pid} ran on a terminal"))
            .output()
    }

    /// Waits until the pseudo-terminal of the spawned command `pid` has shown `needle`.
    pub fn wait_for_spawned_output(&self, pid: u32, needle: &[u8]) -> Vec<u8> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let output = self.spawned_output(pid);
            if super::contains(&output, needle) {
                return output;
            }
            assert!(
                Instant::now() < deadline,
                "the terminal of {pid} did not show \"{}\"; it showed \"{}\"",
                needle.escape_ascii(),
                output.escape_ascii()
            );
            thread::sleep(POLL);
        }
    }

    fn change<T>(&self, change: impl FnOnce(&mut Model) -> T) -> T {
        let mut world = self.settled();
        let result = change(&mut world.model);
        world.write_model();
        result
    }

    /// The state with every `umbriel` request that was answered so far applied. A caller of
    /// `umbriel` has its answer before the window manager in the background acts on the request.
    fn settled(&self) -> MutexGuard<'_, World> {
        let mut world = self.world();
        world.apply_umbriel_requests();
        world
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().expect("the desktop")
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let spawned = std::mem::take(&mut self.world().spawned);
        for mut spawned in spawned {
            if matches!(spawned.child.try_wait(), Ok(None)) {
                if let Some(pid) = Pid::from_raw(spawned.pid.cast_signed()) {
                    let _ = kill_process_group(pid, Signal::KILL);
                }
                let _ = spawned.child.wait();
            }
        }
    }
}

/// The state the window manager in the background and the test share.
struct World {
    files: PathBuf,
    /// The binary that gives a spawned command its pseudo-terminal.
    trampoline: PathBuf,
    model: Model,
    environment: Vec<(String, String)>,
    switching: Switching,
    plans: VecDeque<Spawning>,
    held: bool,
    queued: VecDeque<Queued>,
    pending: Vec<PendingWindow>,
    spawned: Vec<Spawned>,
    umbriel_handled: usize,
    systemd_run_handled: usize,
}

/// A spawn that was asked for and has not run yet.
struct Queued {
    command: Vec<String>,
    spawning: Spawning,
    /// Where its window opens, decided when it was asked for; `None` when none does.
    placement: Option<Placement>,
}

/// Where the window of a spawned command opens.
enum Placement {
    /// On no workspace and no output, as when no monitor is on.
    Unplaced,
    /// On the workspace with this id.
    On(String),
}

/// The window of a running command, due at a time.
struct PendingWindow {
    pid: u32,
    placement: Placement,
    due: Instant,
}

struct Spawned {
    pid: u32,
    command: Vec<String>,
    terminal: Option<Terminal>,
    child: Child,
}

fn run_window_manager(world: &Mutex<World>, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        world.lock().expect("the desktop").step();
        thread::sleep(POLL);
    }
}

impl World {
    fn step(&mut self) {
        let mut changed = self.handle_umbriel();
        self.handle_systemd_run();
        if !self.held {
            while let Some(queued) = self.queued.pop_front() {
                self.run(queued);
            }
        }
        let now = Instant::now();
        let (due, waiting) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|window| window.due <= now);
        self.pending = waiting;
        for window in due {
            match window.placement {
                Placement::On(workspace) if self.model.has_workspace(&workspace) => {
                    self.model.add_window(&workspace, window.pid);
                }
                Placement::On(_) => {
                    let workspace = self.model.focused_workspace();
                    self.model.add_window(&workspace, window.pid);
                }
                Placement::Unplaced => {
                    self.model.add_unplaced_window(window.pid);
                }
            }
            changed = true;
        }
        if changed {
            self.write_model();
        }
    }

    fn apply_umbriel_requests(&mut self) {
        if self.handle_umbriel() {
            self.write_model();
        }
    }

    /// Acts on the `umbriel` requests that succeeded and were not handled yet; whether the
    /// desktop changed.
    fn handle_umbriel(&mut self) -> bool {
        let records = read_records(&self.files.join(UMBRIEL_LOG), 1);
        let handled = self.umbriel_handled;
        self.umbriel_handled = records.len();
        let mut changed = false;
        for (status, words) in records.into_iter().skip(handled) {
            if parse_status(&status) != 0 {
                continue;
            }
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            match words.as_slice() {
                ["msg", "workspace-switch", options @ ..] => {
                    let (Some(index), Some(output)) = (
                        option(options, "--index").and_then(|index| index.parse().ok()),
                        option(options, "--output"),
                    ) else {
                        continue;
                    };
                    changed |= match self.switching {
                        Switching::MovesFocus => self.model.switch(output, index, true),
                        Switching::KeepsFocus => self.model.switch(output, index, false),
                        Switching::Ignored => false,
                    };
                }
                ["msg", "window-focus", window] => {
                    changed |= self.model.focus_window(window);
                }
                ["msg", "spawn", line] => {
                    self.queue(vec![
                        "/bin/sh".to_owned(),
                        "-c".to_owned(),
                        (*line).to_owned(),
                    ]);
                }
                _ => {}
            }
        }
        changed
    }

    fn handle_systemd_run(&mut self) {
        let records = read_records(&self.files.join(SYSTEMD_RUN_LOG), 0);
        let handled = self.systemd_run_handled;
        self.systemd_run_handled = records.len();
        for (_, words) in records.into_iter().skip(handled) {
            if let Some(separator) = words.iter().position(|word| word == "--") {
                self.queue(words[separator + 1..].to_vec());
            }
        }
    }

    fn queue(&mut self, command: Vec<String>) {
        let spawning = self.plans.pop_front().unwrap_or_default();
        let placement = match &spawning.window {
            WindowOpening::Focused if self.model.screens_off() => Some(Placement::Unplaced),
            WindowOpening::Focused => Some(Placement::On(self.model.focused_workspace())),
            WindowOpening::On(workspace) => Some(Placement::On(workspace.clone())),
            WindowOpening::Never => None,
        };
        self.queued.push_back(Queued {
            command,
            spawning,
            placement,
        });
    }

    /// Runs a spawned command as the leader of a session of its own, with the user manager's
    /// environment as its whole environment.
    fn run(&mut self, queued: Queued) {
        let Some((program, args)) = queued.command.split_first() else {
            return;
        };
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let (mut command, terminal) = if queued.spawning.without_terminal {
            let mut command = Command::new(program);
            command
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0);
            (command, None)
        } else {
            let terminal = Terminal::new(LAUNCH_SIZE);
            let command =
                terminal
                    .pty()
                    .program_command(&self.trampoline, OsStr::new(program), &args);
            (command, Some(terminal))
        };
        command
            .env_clear()
            .envs(self.environment.iter().map(|(name, value)| (name, value)));
        let child = command.spawn().expect("a spawned command starts");
        let pid = child.id();
        if let Some(placement) = queued.placement {
            self.pending.push(PendingWindow {
                pid,
                placement,
                due: Instant::now() + queued.spawning.delay,
            });
        }
        self.spawned.push(Spawned {
            pid,
            command: queued.command,
            terminal,
            child,
        });
    }

    fn write_environment(&self) {
        let text: String = self
            .environment
            .iter()
            .flat_map(|(name, value)| [name, "=", value, "\n"])
            .collect();
        write_atomically(&self.files.join(USER_ENVIRONMENT), text.as_bytes());
    }

    fn write_model(&self) {
        let model = &self.model;
        for (name, value) in [
            ("outputs", model.outputs_json()),
            ("workspaces", model.workspaces_json()),
            ("windows", model.windows_json()),
        ] {
            write_atomically(
                &self.files.join(format!("{name}.json")),
                value.to_string().as_bytes(),
            );
        }
        let dark: String = model
            .outputs
            .iter()
            .filter(|output| output.dark())
            .flat_map(|output| [output.name.as_str(), "\n"])
            .collect();
        write_atomically(&self.files.join(DARK_OUTPUTS), dark.as_bytes());
        write_atomically(
            &self.files.join(SCREENS_OFF),
            if model.screens_off() { b"1" } else { b"" },
        );
        let focused = model
            .keyboard_focus()
            .map_or_else(String::new, |window| model.window_json(window).to_string());
        write_atomically(
            &self.files.join(format!("{FOCUSED_WINDOW}.json")),
            focused.as_bytes(),
        );
    }
}

/// The value after `name` in `options`.
fn option<'a>(options: &[&'a str], name: &str) -> Option<&'a str> {
    options
        .iter()
        .position(|option| *option == name)
        .and_then(|position| options.get(position + 1))
        .copied()
}

/// The outputs, workspaces and windows of the desktop.
#[derive(Default)]
struct Model {
    outputs: Vec<DesktopOutput>,
    workspaces: Vec<DesktopWorkspace>,
    windows: Vec<DesktopWindow>,
    /// The window that has the focus while the monitors are off, when one kept it.
    kept_focus: Option<String>,
    workspaces_made: u32,
    windows_made: u32,
}

impl Model {
    /// The desktop of the recorded replies of `outputs`, `workspaces` and `windows`, each with the
    /// entries umbriel listed.
    fn recorded(outputs: &str, workspaces: &str, windows: &str) -> Self {
        let entries =
            |text: &str| -> Vec<Value> { serde_json::from_str(text).expect("recorded entries") };
        let text = |entry: &Value, key: &str| -> String {
            entry[key]
                .as_str()
                .unwrap_or_else(|| panic!("a recorded entry has a text {key}"))
                .to_owned()
        };
        let outputs: Vec<DesktopOutput> = entries(outputs)
            .iter()
            .map(DesktopOutput::recorded)
            .collect();
        // Listed newest first, which the model lists again.
        let workspaces: Vec<DesktopWorkspace> = entries(workspaces)
            .iter()
            .rev()
            .map(|entry| DesktopWorkspace {
                id: text(entry, "id"),
                index: entry["index"]
                    .as_u64()
                    .and_then(|index| u32::try_from(index).ok())
                    .expect("a recorded workspace has an index"),
                output: text(entry, "output"),
                focused_window: Some(text(entry, "focused_window")).filter(|id| !id.is_empty()),
            })
            .collect();
        let windows = entries(windows)
            .iter()
            .map(|entry| DesktopWindow {
                id: text(entry, "id"),
                pid: entry["pid"]
                    .as_u64()
                    .and_then(|pid| u32::try_from(pid).ok())
                    .expect("a recorded window has a pid"),
                app_id: text(entry, "app_id"),
                workspace: text(entry, "workspace"),
                output: text(entry, "output"),
            })
            .collect();
        let workspaces_made = workspaces
            .iter()
            .filter_map(|workspace| workspace.id.strip_prefix("ws-")?.parse().ok())
            .max()
            .unwrap_or_default();
        Self {
            outputs,
            workspaces,
            windows,
            kept_focus: None,
            workspaces_made,
            windows_made: 0,
        }
    }

    fn add_output(&mut self, name: &str) {
        assert!(
            self.outputs.iter().all(|output| output.name != name),
            "the desktop has an output {name} already"
        );
        let workspace = self.add_workspace(name, 1);
        let focused = self.outputs.is_empty();
        let config_name = format!("Test Vendor Monitor {:04}", self.outputs.len() + 1);
        self.outputs.push(DesktopOutput {
            name: name.to_owned(),
            config_name: Some(config_name),
            enabled: true,
            focused,
            active_workspace: workspace,
            powered: Some(true),
            details: Map::new(),
        });
    }

    fn add_workspace(&mut self, output: &str, index: u32) -> String {
        self.workspaces_made += 1;
        let id = format!("ws-{}", self.workspaces_made);
        self.workspaces.push(DesktopWorkspace {
            id: id.clone(),
            index,
            output: output.to_owned(),
            focused_window: None,
        });
        id
    }

    /// Opens a window on `workspace`; a window on the last workspace of its output appends a new
    /// empty one.
    fn add_window(&mut self, workspace: &str, pid: u32) -> String {
        let id = self.next_window_id();
        let (output, index) = {
            let workspace = self.workspace_mut(workspace);
            workspace.focused_window = Some(id.clone());
            (workspace.output.clone(), workspace.index)
        };
        self.windows.push(DesktopWindow {
            id: id.clone(),
            pid,
            app_id: APP_ID.to_owned(),
            workspace: workspace.to_owned(),
            output: output.clone(),
        });
        let last = self
            .workspaces
            .iter()
            .filter(|candidate| candidate.output == output)
            .map(|candidate| candidate.index)
            .max()
            .unwrap_or(index);
        if index == last {
            self.add_workspace(&output, last + 1);
        }
        id
    }

    /// Opens a window on no workspace and no output, and returns its id.
    fn add_unplaced_window(&mut self, pid: u32) -> String {
        let id = self.next_window_id();
        self.windows.push(DesktopWindow {
            id: id.clone(),
            pid,
            app_id: APP_ID.to_owned(),
            workspace: String::new(),
            output: String::new(),
        });
        if self.screens_off() && self.kept_focus.is_some() {
            self.kept_focus = Some(id.clone());
        }
        id
    }

    fn next_window_id(&mut self) -> String {
        self.windows_made += 1;
        format!(
            "{:032x}",
            0x00c0_ffee_0000_u64 + u64::from(self.windows_made)
        )
    }

    /// Shows the workspace `index` on `output`, and gives `output` the focus when `focus`;
    /// whether there was such a workspace.
    fn switch(&mut self, output: &str, index: u32, focus: bool) -> bool {
        let Some(workspace) = self
            .workspaces
            .iter()
            .find(|workspace| workspace.output == output && workspace.index == index)
            .map(|workspace| workspace.id.clone())
        else {
            return false;
        };
        self.output_mut(output).active_workspace = workspace;
        if focus {
            self.focus_output(output);
        }
        true
    }

    /// Shows the window's workspace, focuses its output and gives it the focus; while the monitors
    /// are off, it only moves a kept focus to the window. Whether anything took the focus.
    fn focus_window(&mut self, id: &str) -> bool {
        let Some(window) = self.windows.iter().find(|window| window.id == id).cloned() else {
            return false;
        };
        if self.screens_off() {
            let Some(kept) = &mut self.kept_focus else {
                return false;
            };
            *kept = window.id;
            return true;
        }
        self.workspace_mut(&window.workspace).focused_window = Some(window.id);
        self.output_mut(&window.output).active_workspace = window.workspace;
        self.focus_output(&window.output);
        true
    }

    fn focus_output(&mut self, name: &str) {
        assert!(
            self.outputs.iter().any(|output| output.name == name),
            "the desktop has no output {name}"
        );
        for output in &mut self.outputs {
            output.focused = output.name == name;
        }
    }

    /// Whether an output is enabled and every enabled output is powered off.
    fn screens_off(&self) -> bool {
        let mut enabled = self
            .outputs
            .iter()
            .filter(|output| output.enabled)
            .peekable();
        enabled.peek().is_some() && enabled.all(DesktopOutput::dark)
    }

    /// The workspace the focused output shows.
    fn focused_workspace(&self) -> String {
        self.outputs
            .iter()
            .find(|output| output.focused)
            .map(|output| output.active_workspace.clone())
            .expect("an output has the focus")
    }

    fn keyboard_focus(&self) -> Option<&DesktopWindow> {
        let kept = self.kept_focus.as_deref().filter(|_| self.screens_off());
        let id = kept.or_else(|| {
            let output = self.outputs.iter().find(|output| output.focused)?;
            self.workspaces
                .iter()
                .find(|workspace| workspace.id == output.active_workspace)?
                .focused_window
                .as_deref()
        })?;
        self.windows.iter().find(|window| window.id == id)
    }

    fn has_workspace(&self, id: &str) -> bool {
        self.workspaces.iter().any(|workspace| workspace.id == id)
    }

    fn output(&self, name: &str) -> &DesktopOutput {
        self.outputs
            .iter()
            .find(|output| output.name == name)
            .unwrap_or_else(|| panic!("the desktop has no output {name}"))
    }

    fn output_mut(&mut self, name: &str) -> &mut DesktopOutput {
        self.outputs
            .iter_mut()
            .find(|output| output.name == name)
            .unwrap_or_else(|| panic!("the desktop has no output {name}"))
    }

    fn workspace_mut(&mut self, id: &str) -> &mut DesktopWorkspace {
        self.workspaces
            .iter_mut()
            .find(|workspace| workspace.id == id)
            .unwrap_or_else(|| panic!("the desktop has no workspace {id}"))
    }

    fn outputs_json(&self) -> Value {
        self.outputs
            .iter()
            .map(|output| {
                let mut entry = Value::Object(output.details.clone());
                entry["name"] = json!(output.name);
                entry["enabled"] = json!(output.enabled);
                entry["focused"] = json!(output.focused);
                entry["active_workspace"] = json!(output.active_workspace);
                if let Some(config_name) = &output.config_name {
                    entry["config_name"] = json!(config_name);
                }
                if let Some(powered) = output.powered {
                    entry["powered"] = json!(powered);
                }
                entry
            })
            .collect()
    }

    /// Newest first, so not sorted by output or index.
    fn workspaces_json(&self) -> Value {
        self.workspaces
            .iter()
            .rev()
            .map(|workspace| {
                let output = self.output(&workspace.output);
                let active = output.active_workspace == workspace.id;
                let window_count = self
                    .windows
                    .iter()
                    .filter(|window| window.workspace == workspace.id)
                    .count();
                json!({
                    "id": workspace.id,
                    "name": workspace.index.to_string(),
                    "index": workspace.index,
                    "output": workspace.output,
                    "active": active,
                    "focused": active && output.focused,
                    "occupied": window_count > 0,
                    "window_count": window_count,
                    "focused_window": workspace.focused_window.as_deref().unwrap_or_default(),
                    "layout": "scrolling",
                    "named": false,
                })
            })
            .collect()
    }

    fn windows_json(&self) -> Value {
        self.windows
            .iter()
            .map(|window| self.window_json(window))
            .collect()
    }

    /// The fields of a window that a test may see; never a title.
    fn window_json(&self, window: &DesktopWindow) -> Value {
        let focused = self.workspaces.iter().any(|workspace| {
            workspace.id == window.workspace
                && workspace.focused_window.as_deref() == Some(&window.id)
        });
        json!({
            "id": window.id,
            "pid": window.pid,
            "app_id": window.app_id,
            "workspace": window.workspace,
            "output": window.output,
            "focused": focused,
        })
    }
}

fn default_environment(sandbox: &Sandbox, files: &Path) -> Vec<(String, String)> {
    let sandbox_env = sandbox.env();
    let sandbox_value = |name: &str| {
        sandbox_env
            .iter()
            .find_map(|(known, value)| (known == name).then(|| value.to_str().expect("UTF-8")))
            .expect("a sandbox variable")
            .to_owned()
    };
    [
        ("PATH", path_arg(sandbox.stand_ins.path()).to_owned()),
        ("WAYLAND_DISPLAY", WAYLAND_DISPLAY.to_owned()),
        (
            "UMBRIEL_SOCKET",
            path_arg(&files.join("umbriel.sock")).to_owned(),
        ),
        ("HOME", sandbox_value("HOME")),
        (
            "AGENT_BOARD_RUNTIME_DIR",
            sandbox_value("AGENT_BOARD_RUNTIME_DIR"),
        ),
        ("AGENT_BOARD_STATE", sandbox_value("AGENT_BOARD_STATE")),
        (
            "AGENT_BOARD_PRIVATE_DIR",
            sandbox_value("AGENT_BOARD_PRIVATE_DIR"),
        ),
        ("AGENT_BOARD_PORT", sandbox_value("AGENT_BOARD_PORT")),
        (
            "AGENT_BOARD_PROJECTS_DIR",
            sandbox_value("AGENT_BOARD_PROJECTS_DIR"),
        ),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value))
    .collect()
}

fn write_stand_ins(sandbox: &Sandbox, files: &Path) {
    let files = shell_quote(files);
    sandbox.stand_in(
        "systemctl",
        &format!(
            "#!/bin/sh\n\
             files={files}\n\
             printf '%s\\0' \"$#\" \"$@\" >>\"$files/{SYSTEMCTL_LOG}\"\n\
             if [ \"$#\" -ne 2 ] || [ \"$1\" != --user ] || [ \"$2\" != show-environment ]; then\n\
               printf '%s\\n' \"systemctl stand-in: not supported: $*\" >&2\n\
               exit 1\n\
             fi\n\
             if [ -f \"$files/{SYSTEMCTL_FAILURE}.status\" ]; then\n\
               /bin/cat \"$files/{SYSTEMCTL_FAILURE}.stderr\" >&2\n\
               read -r status <\"$files/{SYSTEMCTL_FAILURE}.status\"\n\
               exit \"$status\"\n\
             fi\n\
             exec /bin/cat \"$files/{USER_ENVIRONMENT}\"\n"
        ),
    );
    sandbox.stand_in(
        "systemd-run",
        &format!(
            "#!/bin/sh\n\
             files={files}\n\
             printf '%s\\0' \"$#\" \"$@\" >>\"$files/{SYSTEMD_RUN_LOG}\"\n\
             [ ! -e \"$files/{SPAWNS_UNANSWERED}\" ] || exec /bin/sleep 600\n"
        ),
    );
    write_umbriel_stand_in(sandbox, &files);
    sandbox.stand_in(
        "alacritty",
        &format!(
            "#!/bin/sh\n\
             printf '%s\\0' \"$@\" >{files}/{TERMINAL_RECORDS}/$$\n\
             [ \"$1\" = -e ] && shift\n\
             TERM={TERMINAL_TERM}\n\
             export TERM\n\
             exec \"$@\"\n"
        ),
    );
    link_launcher_tools(sandbox.stand_ins.path());
}

/// The `umbriel` stand-in, which answers as umbriel does when the monitors are on and when they
/// are all powered off, from the files the window manager keeps in `files`, a quoted path.
fn write_umbriel_stand_in(sandbox: &Sandbox, files: &str) {
    sandbox.stand_in(
        "umbriel",
        &format!(
            "#!/bin/sh\n\
             files={files}\n\
             case $1 in msg) key=msg-$2 ;; *) key=$1 ;; esac\n\
             fail=\"$files/{UMBRIEL_FAILURES}/$key\"\n\
             status=0\n\
             if [ -f \"$fail.status\" ]; then\n\
               read -r status <\"$fail.status\"\n\
               /bin/cat \"$fail.stderr\" >&2\n\
             elif [ -f \"$fail.garbled\" ]; then\n\
               printf '%s\\n' 'not json'\n\
             else\n\
               case $1 in\n\
                 outputs|workspaces|windows) /bin/cat \"$files/$1.json\" ;;\n\
                 {FOCUSED_WINDOW})\n\
                   if [ -s \"$files/{FOCUSED_WINDOW}.json\" ]; then\n\
                     /bin/cat \"$files/{FOCUSED_WINDOW}.json\"\n\
                   else\n\
                     printf '%s\\n' 'error: no focused window' >&2; status=1\n\
                   fi ;;\n\
                 msg)\n\
                   case $2 in\n\
                     workspace-switch)\n\
                       output=\n\
                       index=\n\
                       previous=\n\
                       for word in \"$@\"; do\n\
                         [ \"$previous\" = --output ] && output=$word\n\
                         [ \"$previous\" = --index ] && index=$word\n\
                         previous=$word\n\
                       done\n\
                       if [ -z \"$output\" ] && [ -s \"$files/{SCREENS_OFF}\" ]; then\n\
                         printf '%s\\n' \"error: unknown workspace position: $index\" >&2; status=1\n\
                       elif /bin/grep -qxF \"$output\" \"$files/{DARK_OUTPUTS}\" ||\n\
                         ! /bin/grep -qF \"\\\"name\\\":\\\"$output\\\"\" \"$files/outputs.json\"; then\n\
                         printf '%s\\n' \"error: unknown output: $output\" >&2; status=1\n\
                       fi ;;\n\
                     window-focus)\n\
                       if [ ! -s \"$files/{SCREENS_OFF}\" ] &&\n\
                         ! /bin/grep -qF \"\\\"id\\\":\\\"$3\\\"\" \"$files/windows.json\"; then\n\
                         printf '%s\\n' \"error: unknown window: $3\" >&2; status=1\n\
                       fi ;;\n\
                     spawn) ;;\n\
                     *) printf '%s\\n' \"error: unknown request: $2\" >&2; status=1 ;;\n\
                   esac ;;\n\
                 *) printf '%s\\n' \"error: unknown command: $1\" >&2; status=1 ;;\n\
               esac\n\
             fi\n\
             printf '%s\\0' \"$status\" \"$#\" \"$@\" >>\"$files/{UMBRIEL_LOG}\"\n\
             if [ \"$key\" = msg-spawn ] && [ -e \"$files/{SPAWNS_UNANSWERED}\" ]; then\n\
               exec /bin/sleep 600\n\
             fi\n\
             exit \"$status\"\n"
        ),
    );
}

fn write_failure(base: &Path, status: i32, stderr: &str) {
    fs::write(base.with_extension("stderr"), stderr).expect("a failure's message");
    write_atomically(
        &base.with_extension("status"),
        status.to_string().as_bytes(),
    );
}

/// Replaces `path` at once, so a stand-in never reads half of it.
fn write_atomically(path: &Path, contents: &[u8]) {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    fs::write(&partial, contents).expect("a fixture file is written");
    fs::rename(&partial, path).expect("a fixture file is replaced");
}

/// The complete records of a stand-in's log: each is `leading` fields, the number of arguments
/// and the arguments, every one ended by a NUL. A record still being written is left out.
fn read_records(path: &Path, leading: usize) -> Vec<(String, Vec<String>)> {
    let fields = split_words(&fs::read(path).unwrap_or_default());
    let mut rest = fields.as_slice();
    let mut records = Vec::new();
    while let Some(count) = rest.get(leading) {
        let count: usize = count.parse().expect("a count of arguments");
        let Some(words) = rest.get(leading + 1..leading + 1 + count) else {
            break;
        };
        records.push((rest[..leading].concat(), words.to_vec()));
        rest = &rest[leading + 1 + count..];
    }
    records
}

/// The NUL-ended words of a record; anything after the last NUL is still being written.
fn split_words(bytes: &[u8]) -> Vec<String> {
    let mut words: Vec<String> = bytes
        .split(|&byte| byte == 0)
        .map(|word| String::from_utf8_lossy(word).into_owned())
        .collect();
    words.pop();
    words
}

fn parse_status(status: &str) -> i32 {
    status.parse().expect("an exit status")
}
