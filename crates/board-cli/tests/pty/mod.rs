//! The session host run for real: test-owned pseudo-terminals, the `agent-board` binary started
//! as the session leader on one of them, stand-in programs for `claude` and `claude-cage`, and a
//! temporary runtime directory for the control sockets.
//!
//! The binary gets a controlling terminal without any `unsafe` in the tests: it is its own
//! trampoline, started as `agent-board pty-trampoline <slave> -- agent-board <args>`.

#![allow(dead_code, reason = "each test file uses its own part of the support")]
#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::ffi::{OsStr, OsString};
use std::fmt::{Debug, Write as _};
use std::fs::{self, Permissions};
use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use board_session_host::Size;
use board_session_host::pty::Pty;
use board_session_host::socket_dir::{RUNTIME_DIR_VARIABLE, SocketDirectory};
use board_session_host::terminal::set_window_size;
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process};
use rustix::termios::Termios;
use tempfile::TempDir;

use crate::common::assert_temporary;

mod asking;
mod control_view;
mod desktop;
mod hooked;
mod launched_program;
mod linked;
mod peer;
mod podman;
mod starting;
mod typed_input;

#[allow(
    unused_imports,
    reason = "only the tests of starting sessions need an asking program"
)]
pub use asking::{
    ASKED_SESSION_ID, Asking, board_state, ending_by_name, host_request, terminal_by_name,
};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use control_view::{ControlView, Refused, ViewFrame};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use desktop::{
    Desktop, DesktopOutput, DesktopWindow, DesktopWorkspace, FIRST_OUTPUT, FOREIGN_PID,
    SpawnedProcess, Spawning, Switching, TerminalCall, UmbrielCall, WAYLAND_DISPLAY, WindowOpening,
};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use hooked::{
    HookedSession, by_agent, hook_sample, hooked_world, hooked_world_with, submitted,
};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use launched_program::{LaunchedArguments, NO_HOOK_SET_EXIT, START_SESSION};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use linked::{LAUNCH_SIZE, LinkedSession, LinkedWorld, Location};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use peer::{ConnectError, FakeSessionHost, Frame, Peer, RawClient, frame_type};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use podman::{Lookup, REMOVAL_FAILURE, Removal, call, lookup_and_removal, podman_stand_in};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use starting::{
    QUESTION, Recorded, SECOND_OUTPUT, Starting, TERMINAL, assert_only_known_requests,
    assert_requests, canonical, focus, post_start, post_start_unanswered, separate_spawn, switch,
    words,
};
#[allow(
    unused_imports,
    reason = "each test file uses its own part of the support"
)]
pub use typed_input::{LINE_PROGRAM, LINE_PROGRAM_EXIT, RAW_RECORDER};

/// How long any awaited condition may take.
pub const PATIENCE: Duration = Duration::from_secs(10);
/// How often a process's state or a file is checked while waiting for it.
pub const POLL: Duration = Duration::from_millis(10);
/// How long the reader waits before reading a master that had nothing to give.
const READ_BACKOFF: Duration = Duration::from_millis(10);
const READ_CHUNK: usize = 4096;
/// The port of the board in use, which no test may take.
const LIVE_PORT: u16 = 7433;
/// The only directories that follow the stand-ins on a test's `PATH`.
const SYSTEM_PATH: &str = "/usr/bin:/bin";
/// The programs `bin/agent-board` needs.
const LAUNCHER_TOOLS: [&str; 2] = ["dirname", "readlink"];
const TOOL_DIRECTORIES: [&str; 2] = ["/usr/bin", "/bin"];
/// The default stand-in, which shows that a test started a program it did not replace.
/// It uses no other program, so it works on a `PATH` that holds nothing but stand-ins.
const NOT_REPLACED: &str = "#!/bin/sh\n: >\"${0%/*}/not-replaced\"\nexit 99\n";

/// A pseudo-terminal the test owns: the test holds the master, as a terminal emulator would, and
/// the processes it starts get the slave.
pub struct Terminal {
    /// The only holder of the master besides the reader thread, which has let go of it once
    /// joined; `None` once hung up.
    pty: Option<Arc<Pty>>,
    slave: PathBuf,
    size: Size,
    output: Arc<Output>,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

/// Everything read from the master so far, and a signal for those waiting on it.
#[derive(Default)]
struct Output {
    bytes: Mutex<Vec<u8>>,
    grown: Condvar,
}

impl Terminal {
    pub fn new(size: Size) -> Self {
        let pty = Arc::new(Pty::open(size).expect("a pseudo-terminal opens"));
        let flags = rustix::fs::fcntl_getfl(pty.master()).expect("the master's flags");
        rustix::fs::fcntl_setfl(pty.master(), flags | OFlags::NONBLOCK)
            .expect("the master is made non-blocking");
        let output = Arc::new(Output::default());
        let stop = Arc::new(AtomicBool::new(false));
        let reader = {
            let pty = Arc::clone(&pty);
            let output = Arc::clone(&output);
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("master-reader".into())
                .spawn(move || read_master(&pty, &output, &stop))
                .expect("the reader starts")
        };
        Self {
            slave: pty.slave_path().to_owned(),
            pty: Some(pty),
            size,
            output,
            stop,
            reader: Some(reader),
        }
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn slave_path(&self) -> &Path {
        &self.slave
    }

    /// Types `bytes` into the terminal.
    pub fn write(&self, mut bytes: &[u8]) {
        let deadline = Instant::now() + PATIENCE;
        while !bytes.is_empty() {
            match rustix::io::write(self.pty().master(), bytes) {
                Ok(written) => bytes = &bytes[written..],
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) if Instant::now() < deadline => thread::sleep(POLL),
                Err(error) => panic!("the terminal does not take input: {error}"),
            }
        }
    }

    /// Changes the terminal's size, as a terminal emulator does when its window is resized.
    pub fn set_size(&self, size: Size) {
        set_window_size(self.pty().master(), size).expect("the terminal's size is set");
    }

    /// Everything the terminal has shown so far.
    pub fn output(&self) -> Vec<u8> {
        self.output.bytes.lock().expect("the output").clone()
    }

    /// The output so far, once it contains `needle`.
    pub fn wait_for(&self, needle: &[u8]) -> Vec<u8> {
        let deadline = Instant::now() + PATIENCE;
        let mut bytes = self.output.bytes.lock().expect("the output");
        loop {
            if contains(&bytes, needle) {
                return bytes.clone();
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                panic!(
                    "the terminal did not show \"{}\"; it showed \"{}\"",
                    needle.escape_ascii(),
                    bytes.escape_ascii()
                );
            };
            bytes = self
                .output
                .grown
                .wait_timeout(bytes, left)
                .expect("the output")
                .0;
        }
    }

    /// The terminal's current settings, read from the slave without making it a controlling
    /// terminal.
    pub fn termios(&self) -> Termios {
        rustix::termios::tcgetattr(self.open_slave()).expect("the terminal's settings")
    }

    /// Stops reading the output, as a terminal emulator that hangs does: what is written to the
    /// terminal fills it up, and then writing blocks.
    pub fn stall(&mut self) {
        self.stop_reading();
    }

    /// Closes the master, as a terminal emulator does when its window is closed: the kernel hangs
    /// up the slave.
    pub fn hang_up(&mut self) {
        self.stop_reading();
        let pty = self.pty.take().expect("the terminal has not hung up yet");
        drop(Arc::into_inner(pty).expect("nothing else holds the master"));
    }

    fn pty(&self) -> &Pty {
        self.pty.as_deref().expect("the terminal has not hung up")
    }

    fn open_slave(&self) -> OwnedFd {
        rustix::fs::open(
            &self.slave,
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("the slave opens")
    }

    fn stop_reading(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(reader) = self.reader.take() {
            reader.join().expect("the reader ends cleanly");
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.stop_reading();
    }
}

/// Reads the master until told to stop. The master is non-blocking because closing it while this
/// thread blocks in `read` would not release it, and the slave would never hang up.
fn read_master(pty: &Pty, output: &Output, stop: &AtomicBool) {
    let mut buffer = [0; READ_CHUNK];
    while !stop.load(Ordering::Relaxed) {
        match rustix::io::read(pty.master(), &mut buffer) {
            Ok(read) if read > 0 => {
                output
                    .bytes
                    .lock()
                    .expect("the output")
                    .extend_from_slice(&buffer[..read]);
                output.grown.notify_all();
            }
            Err(Errno::INTR) => {}
            // `EAGAIN` while there is nothing to read, and `EIO` while no process has the slave
            // open, which a process started later may do again.
            _ => thread::sleep(READ_BACKOFF),
        }
    }
}

pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// The arguments of `launch` on the host, which run the `claude` stand-in with `program_args`; the
/// `--` keeps a program argument that is spelt like an option of the launcher the program's.
pub fn launch_args<'a>(name: &'a str, program_args: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["launch", "--name", name, "--host", "--"];
    args.extend_from_slice(program_args);
    args
}

pub fn report_dir() -> TempDir {
    TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a report directory")
}

/// Links into `directory` what `bin/agent-board` needs, for a `PATH` that holds no system
/// directory.
pub fn link_launcher_tools(directory: &Path) {
    for tool in LAUNCHER_TOOLS {
        let found = TOOL_DIRECTORIES
            .iter()
            .map(|system| Path::new(system).join(tool))
            .find(|candidate| candidate.is_file())
            .unwrap_or_else(|| panic!("the system has no {tool}"));
        symlink(found, directory.join(tool)).expect("a link to a tool");
    }
}

pub fn path_arg(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

/// A script that runs `binary` from a link, `<binary>.run`, that is removed before it starts, which
/// is how a binary runs that was removed or replaced in the meantime.
pub fn unlinked_run_of(binary: &Path) -> String {
    format!(
        "#!/bin/sh\n\
         link='{}.run'\n\
         /bin/ln '{}' \"$link\" || exit\n\
         exec 3<\"$link\"\n\
         /bin/rm \"$link\"\n\
         exec /proc/self/fd/3 \"$@\"\n",
        binary.display(),
        binary.display()
    )
}

/// Waits until the file at `path` holds a line equal to `line`.
pub fn wait_for_line(path: &Path, line: &str) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let content = fs::read_to_string(path).unwrap_or_default();
        if content.lines().any(|candidate| candidate == line) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{} never held the line {line:?}; it holds {content:?}",
            path.display()
        );
        thread::sleep(POLL);
    }
}

/// Waits until `condition` holds, for a condition that is neither some output nor a line in a
/// file, such as a file that appears or a session that is listed. `what` names it in the failure.
pub fn wait_until(mut condition: impl FnMut() -> bool, timeout: Duration, what: &str) {
    let deadline = Instant::now() + timeout;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(POLL);
    }
}

pub fn assert_refused(output: &std::process::Output, message: &str) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("agent-board: {message}\n")
    );
    assert!(output.stdout.is_empty(), "{output:?}");
}

/// Asserts that two terminal settings are the same, naming every field that differs.
pub fn assert_same_settings(before: &Termios, after: &Termios) {
    let differences: Vec<String> = [
        difference("input modes", &before.input_modes, &after.input_modes),
        difference("output modes", &before.output_modes, &after.output_modes),
        difference("control modes", &before.control_modes, &after.control_modes),
        difference("local modes", &before.local_modes, &after.local_modes),
        difference(
            "line discipline",
            &before.line_discipline,
            &after.line_discipline,
        ),
        difference(
            "special codes",
            &format!("{:?}", before.special_codes),
            &format!("{:?}", after.special_codes),
        ),
        difference("input speed", &before.input_speed(), &after.input_speed()),
        difference(
            "output speed",
            &before.output_speed(),
            &after.output_speed(),
        ),
    ]
    .into_iter()
    .flatten()
    .collect();

    assert!(
        differences.is_empty(),
        "the terminal settings differ:\n{}",
        differences.join("\n")
    );
}

fn difference<T: PartialEq + Debug + ?Sized>(field: &str, before: &T, after: &T) -> Option<String> {
    (before != after).then(|| format!("{field}: {before:?} before, {after:?} after"))
}

/// The surroundings of the session host's processes: stand-ins for the programs it runs, a home,
/// a state directory, an unused port and a runtime directory for the control sockets. Nothing of
/// the test's own environment reaches the processes.
pub struct Sandbox {
    binary: PathBuf,
    stand_ins: TempDir,
    home: TempDir,
    state: TempDir,
    /// Under the system's temporary directory, which keeps socket paths short.
    runtime: TempDir,
    port: u16,
}

impl Sandbox {
    /// A sandbox whose `claude`, `claude-cage`, `podman` and `gh` only record that they ran and exit
    /// 99: `PATH` continues into the system directories, where a real `podman` and `gh` may exist.
    pub fn new() -> Self {
        let sandbox = Self {
            binary: assert_cmd::cargo::cargo_bin!("agent-board").to_owned(),
            stand_ins: temp_dir(),
            home: temp_dir(),
            state: temp_dir(),
            runtime: TempDir::new().expect("a runtime directory"),
            port: unused_port(),
        };
        fs::create_dir(sandbox.given_scripts()).expect("a directory for the scripts");
        for program in ["claude", "claude-cage", "podman", "gh"] {
            sandbox.stand_in_as_given(program, NOT_REPLACED);
        }
        sandbox
    }

    /// Replaces the board's environment file, which every launch in the sandbox reads. A new
    /// sandbox has none.
    pub fn write_env_file(&self, content: &str) {
        let path = self.env_file();
        fs::create_dir_all(path.parent().expect("its directory")).expect("a config directory");
        fs::write(path, content).expect("the environment file is written");
    }

    /// The board's environment file, below the sandbox's home.
    pub fn env_file(&self) -> PathBuf {
        self.home.path().join(".config/agent-board/agent-board.env")
    }

    /// The state directory of the board in the sandbox.
    pub fn state(&self) -> &Path {
        self.state.path()
    }

    /// The home of the sandbox.
    pub fn home(&self) -> &Path {
        self.home.path()
    }

    /// Runs the `agent-board` at `binary` from now on, instead of the one that was built.
    pub fn run_binary(&mut self, binary: PathBuf) {
        self.binary = binary;
    }

    /// Writes the stand-in program `name`, a `/bin/sh` script. A `claude` and a `claude-cage` have
    /// to be given the hook set, as every launched session is, and end with [`NO_HOOK_SET_EXIT`]
    /// without it; the script sees the arguments without the launcher's own.
    pub fn stand_in(&self, name: &str, script: &str) {
        if let Some(program) = launched_program::in_place_of(name) {
            write_program(&self.given_scripts().join(name), script);
            self.stand_in_as_given(name, &program);
        } else {
            self.stand_in_as_given(name, script);
        }
    }

    /// Writes the stand-in program `name`, whose script sees all arguments it is started with, for
    /// a test of what the launcher gives. [`LaunchedArguments`] takes the launcher's own out.
    pub fn stand_in_as_given(&self, name: &str, script: &str) {
        write_program(&self.stand_ins.path().join(name), script);
    }

    /// Where the scripts are that get their arguments without the launcher's own.
    fn given_scripts(&self) -> PathBuf {
        self.stand_ins.path().join("given")
    }

    /// Whether a stand-in that no test replaced has run.
    pub fn a_default_stand_in_ran(&self) -> bool {
        self.stand_ins.path().join("not-replaced").exists()
    }

    /// Exactly the environment every process the sandbox starts gets.
    pub fn env(&self) -> Vec<(OsString, OsString)> {
        assert_temporary(self.state.path());
        assert_temporary(self.runtime.path());
        let mut path = self.stand_ins.path().as_os_str().to_owned();
        path.push(":");
        path.push(SYSTEM_PATH);
        [
            ("PATH", path),
            ("HOME", self.home.path().into()),
            ("AGENT_BOARD_STATE", self.state.path().into()),
            (
                "AGENT_BOARD_PRIVATE_DIR",
                self.home.path().join("private").into(),
            ),
            ("AGENT_BOARD_PORT", self.port.to_string().into()),
            ("AGENT_BOARD_RUNTIME_DIR", self.runtime.path().into()),
            (
                "AGENT_BOARD_PROJECTS_DIR",
                self.home.path().join(".claude/projects").into(),
            ),
            ("TERM", "xterm-256color".into()),
        ]
        .into_iter()
        .map(|(name, value)| (name.into(), value))
        .collect()
    }

    /// The `PATH` of every process the sandbox starts.
    pub fn search_path(&self) -> OsString {
        self.env()
            .into_iter()
            .find_map(|(name, value)| (name == "PATH").then_some(value))
            .expect("the sandbox has a PATH")
    }

    /// The binary run with `args` and no terminal: its standard input is empty.
    pub fn command<I, S>(&self, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = Command::new(&self.binary);
        command
            .args(args)
            .env_clear()
            .envs(self.env())
            .stdin(Stdio::null());
        command
    }

    /// The binary run with `args` as the session leader on `terminal`, which is its controlling
    /// terminal and its standard streams. Its process ID is the one of the spawned command.
    pub fn session_command<I, S>(&self, terminal: &Terminal, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<OsString> = args
            .into_iter()
            .map(|arg| arg.as_ref().to_owned())
            .collect();
        let mut command =
            terminal
                .pty()
                .program_command(&self.binary, self.binary.as_os_str(), &args);
        command.env_clear().envs(self.env());
        command
    }

    /// Starts the binary with `args` as the session leader on `terminal`.
    pub fn start<I, S>(&self, terminal: &Terminal, args: I) -> Running
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Running::spawn(self.session_command(terminal, args))
    }

    /// Starts `attach <name>` on `terminal`, and returns once `attach` has switched `terminal` to
    /// raw mode, which it does only once it has joined, or once it has ended.
    pub fn attach(&self, terminal: &Terminal, name: &str) -> Running {
        let detached = terminal.termios();
        let mut attach = self.start(terminal, ["attach", name]);
        joined_or_ended(&mut attach, terminal, &detached);
        attach
    }

    /// The directory of the control sockets, found the way the binary finds it in this sandbox.
    pub fn socket_directory(&self) -> SocketDirectory {
        SocketDirectory::from_lookup(
            |variable| {
                (variable == RUNTIME_DIR_VARIABLE)
                    .then(|| self.runtime.path().as_os_str().to_owned())
            },
            None,
        )
        .expect("the sandbox has a runtime directory")
    }

    /// `<runtime>/agent-board`, the directory of the control sockets.
    pub fn socket_dir(&self) -> PathBuf {
        self.runtime.path().join("agent-board")
    }

    pub fn socket_path(&self, name: &str) -> PathBuf {
        self.socket_dir().join(format!("{name}.sock"))
    }
}

/// Waits until `attach` has switched `terminal` away from the `detached` settings, which gives
/// `None`, or has ended, which gives its status.
fn joined_or_ended(
    attach: &mut Running,
    terminal: &Terminal,
    detached: &Termios,
) -> Option<ExitStatus> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(status) = attach.try_wait() {
            return Some(status);
        }
        if !same_settings(&terminal.termios(), detached) {
            return None;
        }
        assert!(
            Instant::now() < deadline,
            "attach neither joined its session nor ended"
        );
        thread::sleep(POLL);
    }
}

fn same_settings(left: &Termios, right: &Termios) -> bool {
    format!("{left:?}") == format!("{right:?}")
}

fn write_program(path: &Path, script: &str) {
    fs::write(path, script).expect("a stand-in is written");
    fs::set_permissions(path, Permissions::from_mode(0o755)).expect("a stand-in is runnable");
}

fn temp_dir() -> TempDir {
    TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a temporary directory")
}

/// A port nothing listens on, never the live board's: nothing the session host runs should use
/// it, but it must not reach a board that is in use if it does.
fn unused_port() -> u16 {
    loop {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|listener| listener.local_addr())
            .expect("an unused port")
            .port();
        if port != LIVE_PORT {
            return port;
        }
    }
}

/// The answer to a terminal query that the query stand-in reports is one line, `answer:` followed
/// by the hex of the bytes that came back (nothing after the colon when none did).
pub const ANSWER_PREFIX: &str = "answer:";
/// The title the screen stand-in sets.
pub const SCREEN_TITLE: &str = "harbor lamp";
/// The words the screen stand-in draws, each as (row, column, text) with rows and columns counted
/// from 1.
pub const SCREEN_WORDS: [(u16, u16, &str); 3] = [
    (3, 5, "amber orchard"),
    (8, 20, "quiet violin"),
    (12, 2, "seven lanterns"),
];
/// What the screen stand-in prints, at the top left corner, when its screen is drawn.
pub const SCREEN_DRAWN: &str = "DRAWN";

/// Shell for the stand-ins that read raw input: `byte` prints the next byte of standard input as
/// two hex digits, and nothing when there is none (the end of the input or a read timeout), and
/// `read_line` puts the next non-empty line, ended by a carriage return or a line feed, in `line`
/// as hex, and fails at the end of the input.
const RAW_INPUT: &str = "\
byte() { dd bs=1 count=1 2>/dev/null | od -An -tx1 | tr -d ' \\n'; }\n\
read_line() {\n\
  line=\n\
  while :; do\n\
    b=$(byte)\n\
    case $b in\n\
      '') return 1 ;;\n\
      0d|0a) [ -n \"$line\" ] && return 0 ;;\n\
      *) line=$line$b ;;\n\
    esac\n\
  done\n\
}\n";
/// `quit` and `again` in hex, to compare with what `read_line` and a byte sequence give.
const QUIT_HEX: &str = "71756974";
const AGAIN_HEX: &str = "616761696e";
/// How long the query stand-in waits for each byte of the answer, in tenths of a second.
const ANSWER_TIMEOUT_TENTHS: u32 = 50;

/// The program that asks its terminal who it is and records what it hears.
///
/// It switches the terminal to raw, prints `READY`, writes the query `ESC [ c`, reads the answer
/// up to its final `c` (giving up after five seconds of silence) and appends it to `report` as
/// `answer:<hex>`. Every input line `again` makes it ask once more; `quit` ends it with status 0.
pub fn query_stand_in(report: &Path) -> String {
    format!(
        "#!/bin/sh\n\
         report={report}\n\
         {RAW_INPUT}\
         query() {{\n\
           printf '\\033[c'\n\
           stty min 0 time {ANSWER_TIMEOUT_TENTHS}\n\
           answer=\n\
           while :; do\n\
             b=$(byte)\n\
             [ -n \"$b\" ] || break\n\
             answer=$answer$b\n\
             [ \"$b\" = 63 ] && break\n\
           done\n\
           stty min 1 time 0\n\
           printf '{ANSWER_PREFIX}%s\\n' \"$answer\" >>\"$report\"\n\
         }}\n\
         stty raw -echo\n\
         printf READY\n\
         query\n\
         while read_line; do\n\
           case $line in\n\
             {AGAIN_HEX}) query ;;\n\
             {QUIT_HEX}) exit 0 ;;\n\
           esac\n\
         done\n",
        report = shell_quote(report),
    )
}

/// The program that draws a full-screen interface.
///
/// It enters the alternate screen, turns on bracketed paste and the mouse modes 1002 and 1006,
/// sets the title [`SCREEN_TITLE`], clears the screen and writes each of [`SCREEN_WORDS`] at its
/// place, then prints [`SCREEN_DRAWN`] in the top left corner. After that it appends every byte
/// it is sent, as it arrives, to `report`, until it has been sent `quit` (which is reported too),
/// and then exits with status 0 without undoing any of the modes.
pub fn screen_stand_in(report: &Path) -> String {
    let words = SCREEN_WORDS
        .iter()
        .fold(String::new(), |mut words, (row, column, text)| {
            writeln!(words, "printf '\\033[{row};{column}H%s' '{text}'")
                .expect("a string takes text");
            words
        });
    format!(
        "#!/bin/sh\n\
         report={report}\n\
         stty raw -echo\n\
         printf '\\033[?1049h\\033[?2004h\\033[?1002h\\033[?1006h'\n\
         printf '\\033]2;{SCREEN_TITLE}\\007\\033[2J'\n\
         {words}\
         printf '\\033[1;1H{SCREEN_DRAWN}'\n\
         seen=\n\
         while :; do\n\
           b=$(dd bs=1 count=1 2>/dev/null | tee -a \"$report\" | od -An -tx1 | tr -d ' \\n')\n\
           [ -n \"$b\" ] || exit 0\n\
           seen=$seen$b\n\
           case $seen in *{QUIT_HEX}) exit 0 ;; esac\n\
         done\n",
        report = shell_quote(report),
    )
}

/// The program that reports the size of its terminal: it prints `READY`, appends the output of
/// `stty size` (rows, then columns) to `report` after it is told that the size changed, and
/// otherwise waits until it is ended. It reads the size once the signal's handler has run, so a
/// change signalled while it handled another is reported too, and the last size always is.
pub fn size_stand_in(report: &Path) -> String {
    format!(
        "#!/bin/sh\n\
         trap 'told=1' WINCH\n\
         printf READY\n\
         while :; do\n\
           if [ -n \"$told\" ]; then told=; stty size >>{report}; fi\n\
           sleep 0.05\n\
         done\n",
        report = shell_quote(report),
    )
}

/// The program that produces a large stream of output on demand: it prints `READY` and waits for
/// a line of input, then writes `lines` lines of `bytes_per_line` bytes each (the line ending
/// included, and untranslated), prints `DONE`, and exits with status 0 after one more line of
/// input. Its terminal does not echo.
pub fn chatty_stand_in(bytes_per_line: usize, lines: usize) -> String {
    let filler = bytes_per_line.saturating_sub(1);
    format!(
        "#!/bin/sh\n\
         stty -echo -opost\n\
         fill=$(head -c {filler} /dev/zero | tr '\\0' x)\n\
         printf READY\n\
         read -r start\n\
         i=0\n\
         while [ \"$i\" -lt {lines} ]; do printf '%s\\n' \"$fill\"; i=$((i + 1)); done\n\
         printf DONE\n\
         read -r end\n"
    )
}

/// `path` as one word of shell, however it is spelt.
fn shell_quote(path: &Path) -> String {
    format!("'{}'", path_arg(path).replace('\'', "'\\''"))
}

/// A process the test started, killed by its own process ID if it still runs when dropped.
pub struct Running {
    child: Child,
}

impl Running {
    pub fn spawn(mut command: Command) -> Self {
        Self {
            child: command.spawn().expect("the process starts"),
        }
    }

    pub fn pid(&self) -> Pid {
        Pid::from_child(&self.child)
    }

    pub fn signal(&self, signal: Signal) {
        kill_process(self.pid(), signal).expect("the process is signalled");
    }

    pub fn try_wait(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().expect("the process's status")
    }

    /// Waits for the process to end.
    pub fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.try_wait() {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "process {} did not end",
                self.pid().as_raw_nonzero()
            );
            thread::sleep(POLL);
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = kill_process(self.pid(), Signal::KILL);
            let _ = self.child.wait();
        }
    }
}
