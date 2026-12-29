//! What `kill` does with everything other than an ordinary ending: names that are no session,
//! leftover sockets, session hosts that do not answer or speak another version, a program process
//! id that is not the session host's child, `--all`, usage errors and refusals.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener as StdUnixListener;
use std::path::Path;
use std::process::{Child, Output, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use board_session_host::Size;
use board_session_host::ledger::FIXED_RESET;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{NameClaim, SessionName};
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::runtime::Builder;
use tokio::sync::oneshot;

use crate::pty::{
    FakeSessionHost, Running, Sandbox, Terminal, assert_refused, launch_args, report_dir,
};

const SIZE: Size = Size { cols: 97, rows: 31 };
const NO_SESSIONS: &str = "no controllable sessions are running\n";
const CAGE_REFUSAL: &str = "kill: this runs on the host, not inside a cage: a cage cannot reach \
     the sessions' control sockets; run it in a terminal on the host";
const NO_RUNTIME_DIRECTORY: &str = "kill: $XDG_RUNTIME_DIR is not set, and the sessions' control \
     sockets live there";
const USAGE_FAILURE_PREFIX: &str = "agent-board: kill: ";
const USAGE_FAILURE_SUFFIX: &str = "see 'agent-board kill --help'\n";
/// The exit status of a launcher whose program was ended by SIGTERM.
const ENDED_BY_SIGTERM: i32 = 143;
/// The least `kill` waits for a session that does not answer: the wait for its control socket to
/// go after the forced stage is five seconds, less a margin for the timer.
const LEAST_WAIT_FOR_A_SILENT_SESSION: Duration = Duration::from_millis(4500);
/// How long into `kill` a test lets go of a name that it holds.
const RELEASED_AFTER: Duration = Duration::from_secs(1);

/// Writes its process id to `pid` in its working directory, prints `READY` and runs until it is
/// ended.
const SESSION_PROGRAM: &str = "#!/bin/sh\necho $$ >pid\nprintf READY\nexec sleep 300\n";

fn sandbox() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", SESSION_PROGRAM);
    sandbox
}

/// A session started on a terminal of its own, in a directory of its own.
struct Launched {
    name: String,
    terminal: Terminal,
    launcher: Running,
    directory: TempDir,
}

fn launch(sandbox: &Sandbox, name: &str) -> Launched {
    let directory = report_dir();
    let terminal = Terminal::new(SIZE);
    let mut command = sandbox.session_command(&terminal, launch_args(name, &[]));
    command.current_dir(directory.path());
    let launcher = Running::spawn(command);
    terminal.wait_for(b"READY");
    Launched {
        name: name.to_owned(),
        terminal,
        launcher,
        directory,
    }
}

impl Launched {
    fn program(&self) -> Pid {
        let pid = fs::read_to_string(self.directory.path().join("pid")).expect("the program's pid");
        pid_of(pid.trim().parse().expect("a process id"))
    }

    /// Checks that nothing has ended the session: its launcher and its program run.
    fn assert_running(&mut self) {
        assert!(
            self.launcher.try_wait().is_none(),
            "the launcher of {} has ended",
            self.name
        );
        assert!(
            is_alive(self.program()),
            "the program of {} has ended",
            self.name
        );
    }

    /// Waits for the launcher to leave because its program was ended by SIGTERM.
    fn assert_ended(&mut self) {
        assert_eq!(
            self.launcher.wait().code(),
            Some(ENDED_BY_SIGTERM),
            "the launcher of {}",
            self.name
        );
    }

    /// Ends the session with `kill`.
    fn end(&mut self, sandbox: &Sandbox) {
        let output = kill(sandbox, &[&self.name]);
        assert_outcome(&output, 0, &format!("session {} ended\n", self.name), "");
        self.assert_ended();
    }
}

fn pid_of(raw: i32) -> Pid {
    Pid::from_raw(raw).expect("a process id that is not 0")
}

/// Whether process `pid` exists, which sends it no signal.
fn is_alive(pid: Pid) -> bool {
    test_kill_process(pid).is_ok()
}

fn kill(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .command(std::iter::once("kill").chain(args.iter().copied()))
        .output()
        .expect("kill runs")
}

fn assert_outcome(output: &Output, code: i32, stdout: &str, stderr: &str) {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        stdout,
        "{output:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        stderr,
        "{output:?}"
    );
}

/// The names `list` shows.
fn listed_names(sandbox: &Sandbox) -> Vec<String> {
    let output = sandbox.command(["list"]).output().expect("list runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let listing = String::from_utf8(output.stdout).expect("UTF-8 on stdout");
    if listing == NO_SESSIONS {
        return Vec::new();
    }
    listing
        .lines()
        .skip(1)
        .map(|line| line.split_whitespace().next().expect("a name").to_owned())
        .collect()
}

/// The names in the control socket directory, sorted; none when it does not exist.
fn entries(sandbox: &Sandbox) -> Vec<String> {
    let Ok(read) = fs::read_dir(sandbox.socket_dir()) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a UTF-8 name")
        })
        .collect();
    names.sort();
    names
}

/// What `kill` without `--force` says of a session host that offers `versions`.
fn cannot_reach(name: &str, versions: &str) -> String {
    format!(
        "session {name} was started by an agent-board that speaks protocol version(s) \
         {versions}, and this one speaks [1]; it keeps running, but this agent-board cannot \
         reach it; 'agent-board kill --force {name}' ends it"
    )
}

/// Starts a session, kills its session host and waits until the terminal guard has reset the
/// terminal, which leaves the control socket and the lock file behind. The terminal is returned
/// so that it stays open.
fn leave_a_leftover(sandbox: &Sandbox, name: &str) -> Terminal {
    let mut session = launch(sandbox, name);
    assert!(sandbox.socket_path(name).exists());

    session.launcher.signal(Signal::KILL);
    session.launcher.wait();

    session.terminal.wait_for(FIXED_RESET);
    assert!(sandbox.socket_path(name).exists());
    assert!(sandbox.socket_dir().join(format!("{name}.lock")).exists());
    session.terminal
}

fn session_name(name: &str) -> SessionName {
    name.parse().expect("a valid session name")
}

#[test]
fn a_name_that_is_no_session_is_refused() {
    let sandbox = sandbox();

    let output = kill(&sandbox, &["nowhere"]);

    assert_refused(&output, "kill: there is no session named nowhere");
}

#[test]
fn a_leftover_socket_is_an_unknown_name_and_is_removed() {
    let sandbox = sandbox();
    let _terminal = leave_a_leftover(&sandbox, "ghost");

    let output = kill(&sandbox, &["ghost"]);

    assert_refused(&output, "kill: there is no session named ghost");
    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn the_other_names_are_ended_when_one_is_unknown_and_the_status_is_1() {
    let sandbox = sandbox();
    let mut a = launch(&sandbox, "a");
    let mut b = launch(&sandbox, "b");

    let output = kill(&sandbox, &["a", "nowhere", "b"]);

    assert_outcome(
        &output,
        1,
        "session a ended\nsession b ended\n",
        "agent-board: kill: there is no session named nowhere\n",
    );
    a.assert_ended();
    b.assert_ended();
}

#[test]
fn a_session_whose_socket_never_answers_is_not_ended_and_its_files_are_kept() {
    let sandbox = sandbox();
    let directory = sandbox.socket_directory();
    directory.ensure().expect("the socket directory");
    let silent = session_name("silent");
    let claim = directory.claim(&silent).expect("the name is free");
    // Connecting to a listener that never accepts succeeds and then gets no answer.
    let never_accepting = StdUnixListener::bind(directory.socket_path(&silent)).expect("a socket");

    let started = Instant::now();
    let output = kill(&sandbox, &["silent"]);
    let waited = started.elapsed();

    assert_outcome(
        &output,
        1,
        "",
        "agent-board: kill: nothing answers on the control socket of session silent; \
         'agent-board kill --force silent' ends it\n",
    );
    assert!(
        waited >= LEAST_WAIT_FOR_A_SILENT_SESSION,
        "kill gave up after {waited:?}"
    );
    assert_eq!(entries(&sandbox), ["silent.lock", "silent.sock"]);
    drop(never_accepting);
    claim.release().expect("the claim is given up");
}

#[test]
fn a_session_that_lets_go_of_its_name_while_kill_waits_has_ended() {
    let sandbox = sandbox();
    let directory = sandbox.socket_directory();
    directory.ensure().expect("the socket directory");
    let starting = session_name("starting");
    let claim = directory.claim(&starting).expect("the name is free");
    // Connecting to a socket nobody listens on is refused, which a session host that is not yet
    // listening, or no longer, also does.
    drop(StdUnixListener::bind(directory.socket_path(&starting)).expect("a socket"));

    let kill = sandbox
        .command(["kill", "starting"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("kill starts");
    thread::sleep(RELEASED_AFTER);
    fs::remove_file(directory.socket_path(&starting)).expect("the socket is removed");
    claim.release().expect("the claim is given up");
    let output = kill.wait_with_output().expect("kill ends");

    assert_outcome(&output, 0, "session starting ended\n", "");
    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn a_session_host_without_a_common_version_is_not_reached_and_keeps_running() {
    let sandbox = sandbox();
    let _fake = FakeSessionHost::start(&sandbox, "older", &[0]);

    let output = kill(&sandbox, &["older"]);

    assert_refused(&output, &format!("kill: {}", cannot_reach("older", "[0]")));
    assert_eq!(entries(&sandbox), ["older.lock", "older.sock"]);
}

/// A shell with a sleeping child of its own, whose process id is that of a process that is not a
/// child of any session host. Both are killed by their process ids when it is dropped.
struct Grandchild {
    shell: Child,
    sleeper: Pid,
}

impl Grandchild {
    fn start() -> Self {
        let mut shell = std::process::Command::new("sh")
            .args(["-c", "sleep 300 & echo $!; wait"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("sh starts");
        let mut line = String::new();
        BufReader::new(shell.stdout.as_mut().expect("stdout is piped"))
            .read_line(&mut line)
            .expect("sh prints the process id of its child");
        let sleeper = pid_of(line.trim().parse().expect("a process id"));
        Self { shell, sleeper }
    }
}

impl Drop for Grandchild {
    fn drop(&mut self) {
        let _ = self.shell.kill();
        let _ = self.shell.wait();
        let _ = kill_process(self.sleeper, Signal::KILL);
    }
}

/// A session host that is not one, whose session information names a program that is not its
/// child, as when the program had gone and its process id was given to another process. It
/// answers one connection, takes its name claim like the real one, and goes (removes its control
/// socket and lets go of the name) `GONE_AFTER` after that connection came.
struct ReusedPidHost {
    stop: Option<oneshot::Sender<()>>,
    server: Option<JoinHandle<()>>,
}

impl ReusedPidHost {
    const GONE_AFTER: Duration = Duration::from_secs(1);

    fn start(sandbox: &Sandbox, name: &str, program_pid: u32) -> Self {
        let directory = sandbox.socket_directory();
        directory.ensure().expect("the socket directory");
        let session = session_name(name);
        let claim = directory.claim(&session).expect("the name is free");
        let socket = directory.socket_path(&session);
        let listener = StdUnixListener::bind(&socket).expect("the socket binds");
        fs::set_permissions(&socket, Permissions::from_mode(0o600)).expect("the socket is private");
        listener
            .set_nonblocking(true)
            .expect("the listener is non-blocking");
        let info = SessionInfo {
            name: name.to_owned(),
            kind: SessionKind::Claude,
            location: SessionLocation::Host,
            directory: "/".to_owned(),
            program_pid,
            session_host_pids: vec![std::process::id()],
            size: SIZE,
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: false,
            resumed_start: None,
        };

        let (stop, stopped) = oneshot::channel();
        let server = thread::Builder::new()
            .name("reused-pid-host".into())
            .spawn(move || serve(listener, &info, stopped, &socket, claim))
            .expect("the session host starts");
        Self {
            stop: Some(stop),
            server: Some(server),
        }
    }
}

impl Drop for ReusedPidHost {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn serve(
    listener: StdUnixListener,
    info: &SessionInfo,
    stopped: oneshot::Receiver<()>,
    socket: &Path,
    claim: NameClaim,
) {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the session host's runtime");
    runtime.block_on(async move {
        let listener = UnixListener::from_std(listener).expect("the listener");
        tokio::select! {
            () = answer_once_and_linger(&listener, info) => {}
            _ = stopped => {}
        }
    });
    let _ = fs::remove_file(socket);
    let _ = claim.release();
}

async fn answer_once_and_linger(listener: &UnixListener, info: &SessionInfo) {
    let Ok((mut stream, _)) = listener.accept().await else {
        return;
    };
    let first_connection = tokio::time::Instant::now();
    let ours = Hello::new(Role::SessionHost);
    if protocol::accept(&mut stream, &ours).await.is_ok()
        && protocol::write_message(&mut stream, &Message::SessionInfo(info.clone()))
            .await
            .is_ok()
    {
        // What the client says on its way out is read, so that closing the connection does not
        // reset what it has not read yet.
        let _ = tokio::time::timeout(ReusedPidHost::GONE_AFTER, async {
            while let Ok(Some(_)) = protocol::read_message(&mut stream).await {}
        })
        .await;
    }
    drop(stream);
    tokio::time::sleep_until(first_connection + ReusedPidHost::GONE_AFTER).await;
}

#[test]
fn a_program_process_id_that_is_not_the_session_hosts_child_is_never_signalled() {
    let sandbox = sandbox();
    let grandchild = Grandchild::start();
    let program_pid = u32::try_from(grandchild.sleeper.as_raw_nonzero().get()).expect("a pid");
    let _host = ReusedPidHost::start(&sandbox, "reused", program_pid);

    let output = kill(&sandbox, &["reused"]);

    assert_outcome(&output, 0, "session reused ended\n", "");
    assert!(
        is_alive(grandchild.sleeper),
        "kill signalled a process that is no child of the session host"
    );
}

#[test]
fn all_ends_every_session_in_name_order_at_the_same_time() {
    let sandbox = sandbox();
    let mut sessions = ["charlie", "alpha", "bravo"].map(|name| launch(&sandbox, name));

    let output = kill(&sandbox, &["--all"]);

    assert_outcome(
        &output,
        0,
        "session alpha ended\nsession bravo ended\nsession charlie ended\n",
        "",
    );
    for session in &mut sessions {
        session.assert_ended();
    }
    assert_eq!(listed_names(&sandbox), Vec::<String>::new());
}

#[test]
fn all_says_so_when_no_session_is_running() {
    let sandbox = sandbox();

    let output = kill(&sandbox, &["--all"]);

    assert_outcome(&output, 0, NO_SESSIONS, "");
}

#[test]
fn all_removes_a_leftover_socket_and_says_no_session_is_running() {
    let sandbox = sandbox();
    let _terminal = leave_a_leftover(&sandbox, "ghost");

    let output = kill(&sandbox, &["--all"]);

    assert_outcome(&output, 0, NO_SESSIONS, "");
    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn all_ends_the_sessions_it_can_and_names_the_session_host_it_cannot_reach() {
    let sandbox = sandbox();
    let mut web = launch(&sandbox, "web");
    let mut api = launch(&sandbox, "api");
    let _older = FakeSessionHost::start(&sandbox, "older", &[0]);

    let output = kill(&sandbox, &["--all"]);

    assert_outcome(
        &output,
        1,
        "session api ended\nsession web ended\n",
        &format!("agent-board: kill: {}\n", cannot_reach("older", "[0]")),
    );
    api.assert_ended();
    web.assert_ended();
    let left = entries(&sandbox);
    assert!(
        ["older.lock", "older.sock"]
            .iter()
            .all(|file| left.iter().any(|entry| entry == file)),
        "the session host that was not reached lost its files: {left:?}"
    );
}

/// What `kill --force` says of a session whose session host it ended.
fn ended_by_force(name: &str) -> String {
    format!(
        "session {name} ended by force; its program lost its terminal and normally ends with it, \
         but a cage session's container may still run\n"
    )
}

/// Checks that `kill` leaves `session` running and names `--force`, and that `kill --force` ends
/// its session host and removes its files.
fn assert_only_force_ends(sandbox: &Sandbox, mut session: Launched) {
    let name = session.name.clone();

    let plain = kill(sandbox, &[&name]);

    assert_eq!(plain.status.code(), Some(1), "{plain:?}");
    assert!(
        String::from_utf8_lossy(&plain.stderr)
            .ends_with(&format!("; 'agent-board kill --force {name}' ends it\n")),
        "{plain:?}"
    );
    session.assert_running();

    let forced = kill(sandbox, &["--force", &name]);

    assert_outcome(&forced, 0, &ended_by_force(&name), "");
    session.assert_ended();
    assert_eq!(entries(sandbox), Vec::<String>::new());
    let mut next = launch(sandbox, &name);
    next.end(sandbox);
}

#[test]
fn only_force_ends_a_session_whose_session_host_is_silent() {
    let sandbox = sandbox();
    let session = launch(&sandbox, "silent");
    session.launcher.signal(Signal::STOP);

    assert_only_force_ends(&sandbox, session);
}

#[test]
fn only_force_ends_a_session_without_a_common_version() {
    let sandbox = sandbox();
    let session = launch(&sandbox, "older");
    let _fake = FakeSessionHost::in_place_of(&sandbox, "older", &[0]);

    assert_only_force_ends(&sandbox, session);
}

#[test]
fn only_force_ends_a_session_that_cannot_be_read() {
    let sandbox = sandbox();
    let session = launch(&sandbox, "mute");
    let _fake = FakeSessionHost::in_place_of(&sandbox, "mute", &[1]);

    assert_only_force_ends(&sandbox, session);
}

#[test]
fn force_ends_an_answering_session_as_without_it() {
    let sandbox = sandbox();
    let mut session = launch(&sandbox, "steady");

    let output = kill(&sandbox, &["--force", "steady"]);

    assert_outcome(&output, 0, "session steady ended\n", "");
    session.assert_ended();
}

#[test]
fn force_and_all_end_the_silent_session_and_the_answering_one_politely() {
    let sandbox = sandbox();
    let elsewhere = self::sandbox();
    let mut api = launch(&sandbox, "api");
    let mut silent = launch(&sandbox, "silent");
    let mut namesake = launch(&elsewhere, "silent");
    silent.launcher.signal(Signal::STOP);

    let output = kill(&sandbox, &["--force", "--all"]);

    assert_outcome(
        &output,
        0,
        &format!("session api ended\n{}", ended_by_force("silent")),
        "",
    );
    api.assert_ended();
    silent.assert_ended();
    assert_eq!(listed_names(&sandbox), Vec::<String>::new());
    namesake.assert_running();
    namesake.end(&elsewhere);
}

#[test]
fn force_and_all_go_on_after_a_name_that_no_session_host_holds() {
    let sandbox = sandbox();
    let mut web = launch(&sandbox, "web");
    // The test itself holds this name, so a signal to its holder would end the test.
    let _held_by_the_test = FakeSessionHost::start(&sandbox, "held", &[0]);

    let output = kill(&sandbox, &["--force", "--all"]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "session web ended\n"
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains(&format!(
            "no process was signalled: process {}, which holds its name, is no session host",
            std::process::id()
        )),
        "{said}"
    );
    web.assert_ended();
}

#[test]
fn a_usage_error_ends_nothing() {
    let sandbox = sandbox();
    let mut session = launch(&sandbox, "steady");

    for (args, reason) in [
        (
            &[][..],
            "the following required arguments were not provided: <NAME>...",
        ),
        (
            &["--all", "steady"],
            "the argument '--all' cannot be used with '[NAME]...'",
        ),
    ] {
        let output = kill(&sandbox, args);

        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(
            message.starts_with(&format!("{USAGE_FAILURE_PREFIX}{reason}\n"))
                && message.ends_with(USAGE_FAILURE_SUFFIX),
            "kill {args:?} said {message:?}"
        );
        session.assert_running();
        assert_eq!(listed_names(&sandbox), ["steady"]);
    }

    session.end(&sandbox);
}

#[test]
fn kill_is_refused_inside_a_cage_and_without_a_runtime_directory_and_ends_nothing() {
    let sandbox = sandbox();
    let mut session = launch(&sandbox, "steady");

    for args in [&["steady"][..], &["--all"], &["--force", "steady"]] {
        let in_a_cage = sandbox
            .command(std::iter::once("kill").chain(args.iter().copied()))
            .env("AGENT_CAGE", "1")
            .output()
            .expect("kill runs");
        assert_refused(&in_a_cage, CAGE_REFUSAL);

        let without_a_runtime_directory = sandbox
            .command(std::iter::once("kill").chain(args.iter().copied()))
            .env_remove("AGENT_BOARD_RUNTIME_DIR")
            .output()
            .expect("kill runs");
        assert_refused(&without_a_runtime_directory, NO_RUNTIME_DIRECTORY);

        session.assert_running();
        assert_eq!(listed_names(&sandbox), ["steady"]);
    }

    session.end(&sandbox);
}
