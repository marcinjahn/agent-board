//! `GET /api/machine`, with made-up files in place of the system's but for one test, which reads
//! the processes it started itself.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::cell::Cell;
use std::fs::{self, File, Permissions};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use board_core::config::Config;
use board_server::MachineSettings;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

use crate::common::{Harness, capture_logs, logged, no_machine_files};

/// Long enough that a value which lasts from one sample to the next is not missed.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);
const NOW: &str = "2030-01-01T04:00:00Z";
const NOW_WRITTEN: &str = "2030-01-01T04:00:00.000Z";

/// A board that reads made-up files, which a test writes.
pub(crate) struct Machine {
    files: TempDir,
    board: Harness,
    background: JoinHandle<()>,
}

impl Machine {
    /// A board over the files that `write` made before it started.
    fn start(write: impl FnOnce(&Files)) -> Self {
        Self::start_with(|_, _| {}, |_| {}, write)
    }

    /// As [`Self::start`], with the configuration that `configure` makes given the directory of
    /// the files, and the settings that `adjust` makes.
    pub(crate) fn start_with(
        configure: impl FnOnce(&mut Config, &Path),
        adjust: impl FnOnce(&mut MachineSettings),
        write: impl FnOnce(&Files),
    ) -> Self {
        let files = tempfile::tempdir().expect("a directory for the files");
        let directory = files.path();
        write(&Files(directory.to_owned()));
        let mut settings = MachineSettings {
            sample_interval: SAMPLE_INTERVAL,
            stat_file: directory.join("stat"),
            meminfo_file: directory.join("meminfo"),
            proc_directory: directory.join("proc"),
            control_groups: directory.join("cgroup"),
            clock: Arc::new(|| NOW.parse().expect("a timestamp")),
            ..no_machine_files(directory)
        };
        adjust(&mut settings);
        let board = Harness::with_machine_files(|config| configure(config, directory), settings);
        let background = board.app.spawn_background().expect("background tasks");
        Self {
            files,
            board,
            background,
        }
    }

    fn files(&self) -> Files {
        Files(self.files.path().to_owned())
    }

    async fn answer(&self) -> Value {
        let reply = self.board.get("/api/machine").await;
        assert_eq!(reply.status, StatusCode::OK);
        reply.json()
    }

    /// Asks until the answer is as `holds` says.
    pub(crate) async fn until(&self, holds: impl Fn(&Value) -> bool, what: &str) -> Value {
        let waiting = async {
            loop {
                let answer = self.answer().await;
                if holds(&answer) {
                    return answer;
                }
                tokio::time::sleep(POLL).await;
            }
        };
        let answer = tokio::time::timeout(PATIENCE, waiting).await;
        assert!(answer.is_ok(), "waited in vain for {what}");
        answer.expect("an answer")
    }

    /// The board of a session that runs for as long as the returned file is kept.
    pub(crate) fn live_session(&self, sid: &str, name: &str, program: u32) -> File {
        self.board.write_board(
            sid,
            &json!({
                "version": 1,
                "seq": 3,
                "session": {"title": "Work"},
                "items": {},
                "deliveries": {},
                "link": {"name": name, "programPid": program, "location": "host", "cwd": "/work"},
            }),
        );
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    /// Answers as the session host `name` with the pid `session_host`, which runs `program`.
    pub(crate) fn serve_session_host(
        &self,
        name: &str,
        location: SessionLocation,
        session_host: u32,
        program: u32,
    ) {
        let name: SessionName = name.parse().expect("a session name");
        let sockets = SocketDirectory::new(sockets_in(self.files.path()));
        let listener = UnixListener::bind(sockets.socket_path(&name)).expect("a socket");
        let info = SessionInfo {
            name: name.to_string(),
            kind: SessionKind::Claude,
            location,
            directory: "/work".to_owned(),
            program_pid: program,
            session_host_pids: vec![session_host],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: false,
            resumed_start: None,
        };
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let hello = Hello::new(Role::SessionHost);
                if protocol::accept(&mut stream, &hello).await.is_ok() {
                    let info = Message::SessionInfo(info.clone());
                    // The board may have stopped asking.
                    let _ = protocol::write_message(&mut stream, &info).await;
                }
            }
        });
    }

    pub(crate) async fn stop(self) {
        self.board.app.shutdown().cancel();
        tokio::time::timeout(PATIENCE, self.background)
            .await
            .expect("the background tasks end")
            .expect("no background task panics");
    }
}

/// The directory of the control sockets beside the made-up files of `directory`.
pub(crate) fn sockets_in(directory: &Path) -> PathBuf {
    let sockets = directory.join("sockets");
    fs::create_dir_all(&sockets).expect("a directory for the sockets");
    sockets
}

pub(crate) struct Files(pub(crate) PathBuf);

impl Files {
    pub(crate) fn write(&self, name: &str, text: &str) {
        // Renamed into place, so that no sample reads half a file.
        let part = self.0.join(format!("{name}.part"));
        let directory = part.parent().expect("a file in a directory");
        fs::create_dir_all(directory).expect("the directory of the file");
        fs::write(&part, text).expect("a made-up file");
        fs::rename(part, self.0.join(name)).expect("the file in place");
    }

    fn stat(&self, busy: u64, idle: u64) {
        self.write("stat", &format!("cpu  {busy} 0 0 {idle} 0 0 0 0 0 0\n"));
    }

    fn meminfo(&self, available_kib: u64) {
        let text = format!("MemTotal: 16000 kB\nMemAvailable: {available_kib} kB\n");
        self.write("meminfo", &text);
    }
}

#[tokio::test]
async fn it_is_measuring_and_then_tells_the_values_of_the_files() {
    let machine = Machine::start(|files| {
        files.stat(100, 300);
        files.meminfo(6000);
    });

    assert_eq!(
        machine.answer().await,
        json!({
            "cpu": {"state": "measuring", "history": []},
            "memory": {"state": "measuring", "history": []},
            "sessions": {"state": "measuring", "list": []},
        })
    );
    machine
        .until(|answer| answer["memory"]["state"] == "ok", "a first sample")
        .await;

    // The memory goes first: a sample that sees the new CPU times then sees the new memory too.
    machine.files().meminfo(4000);
    machine.files().stat(200, 600);
    let answer = machine
        .until(|answer| answer["cpu"]["state"] == "ok", "the CPU use")
        .await;

    // Compared whole, so that no other field goes unnoticed.
    assert_eq!(
        answer,
        json!({
            "cpu": {
                "state": "ok",
                "percent": 25.0,
                "history": [{"at": NOW_WRITTEN, "percent": 25.0}],
            },
            "memory": {
                "state": "ok",
                "usedBytes": 12_288_000,
                "totalBytes": 16_384_000,
                "history": [{"at": NOW_WRITTEN, "usedBytes": 12_288_000}],
            },
            "sessions": {
                "state": "ok",
                "list": [],
                "other": {"cpuPercent": 25.0, "memoryBytes": 12_288_000},
            },
        })
    );
    machine.stop().await;
}

#[tokio::test]
async fn without_the_files_neither_meter_is_available() {
    let machine = Machine::start(|_| {});

    let answer = machine
        .until(
            |answer| answer["cpu"]["state"] == "not_available",
            "a sample",
        )
        .await;

    assert_eq!(
        answer,
        json!({
            "cpu": {"state": "not_available", "history": []},
            "memory": {"state": "not_available", "history": []},
            "sessions": {"state": "measuring", "list": []},
        })
    );
    machine.stop().await;
}

#[tokio::test]
async fn a_missing_file_makes_its_own_meter_alone_not_available() {
    let without_stat = Machine::start(|files| files.meminfo(6000));
    let answer = without_stat
        .until(
            |answer| answer["cpu"]["state"] == "not_available",
            "a sample without the CPU times",
        )
        .await;
    assert_eq!(answer["memory"]["state"], "ok");
    without_stat.stop().await;

    let without_meminfo = Machine::start(|files| files.stat(100, 300));
    let answer = without_meminfo
        .until(
            |answer| answer["memory"]["state"] == "not_available",
            "a sample without the memory",
        )
        .await;
    assert_eq!(answer["cpu"]["state"], "measuring");
    without_meminfo.stop().await;
}

/// The state of session `sid` in `answer`, if it has a line.
fn session<'a>(answer: &'a Value, sid: &str) -> Option<&'a Value> {
    let list = answer["sessions"]["list"].as_array()?;
    list.iter().find(|session| session["sessionId"] == sid)
}

fn is_in_state(answer: &Value, sid: &str, state: &str) -> bool {
    session(answer, sid).is_some_and(|session| session["state"] == state)
}

const SESSION_HOST: u32 = 48210;
const PROGRAM: u32 = 48211;
const CONTAINER: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

/// The files of a session in a cage: its processes, its container and the record of that.
fn write_cage(files: &Files) {
    files.stat(1000, 9000);
    files.meminfo(6000);
    files.write("proc/uptime", "9000000.00 1.00\n");
    for (pid, parent, started) in [
        (SESSION_HOST, 1, 1_234_000),
        (PROGRAM, SESSION_HOST, 1_234_567),
    ] {
        files.write(
            &format!("proc/{pid}/stat"),
            &format!(
                "{pid} (undisclosed-name) S {parent} 1 1 0 -1 0 0 0 0 0 5 0 0 0 20 0 1 0 {started} 0 0\n"
            ),
        );
        files.write(&format!("proc/{pid}/smaps_rollup"), "Pss_Anon: 100 kB\n");
        files.write(&format!("proc/{pid}/cmdline"), "undisclosed-command");
        files.write(
            &format!("proc/{pid}/environ"),
            "UNDISCLOSED=undisclosed-value",
        );
    }
    let scope = format!("undisclosed-user.slice/libpod-{CONTAINER}.scope");
    files.write(&format!("cgroup/{scope}/cpu.stat"), "usage_usec 5000\n");
    files.write(&format!("cgroup/{scope}/memory.current"), "3000\n");
    files.write(
        &format!("cgroup/{scope}/memory.stat"),
        "inactive_file 1000\nactive_file 500\n",
    );
    let record = json!({
        "version": 1,
        "wrapperPid": PROGRAM,
        "wrapperStartTicks": 1_234_567,
        "containerId": CONTAINER,
        "cgroupPath": format!("/{scope}"),
    });
    let name = format!("run/agent-cage/container-{PROGRAM}.json");
    files.write(&name, &record.to_string());
    // Whatever the umask of the test is.
    for (path, mode) in [("run/agent-cage", 0o700), (name.as_str(), 0o600)] {
        fs::set_permissions(files.0.join(path), Permissions::from_mode(mode))
            .expect("the mode of a made-up file");
    }
}

/// Writes a stand-in for podman that notes its calls in the file `podman-calls` of `files`, and
/// gives its directory.
fn write_podman(files: &Path) -> PathBuf {
    let programs = files.join("bin");
    fs::create_dir_all(&programs).expect("a directory for the programs");
    let podman = programs.join("podman");
    let calls = files.join("podman-calls");
    let script = format!("#!/bin/sh\necho called >> '{}'\n", calls.display());
    fs::write(&podman, script).expect("a stand-in podman");
    fs::set_permissions(&podman, Permissions::from_mode(0o755)).expect("its mode");
    programs
}

#[tokio::test]
async fn a_session_in_a_cage_has_figures_and_nothing_else_of_it_is_told() {
    const SID: &str = "cage-with-figures";
    capture_logs();
    let machine = Machine::start_with(
        |config, files| {
            config.search_path = Some(write_podman(files).into());
            config.control_sockets = Some(sockets_in(files));
        },
        |settings| {
            let files = settings.proc_directory.parent().expect("a parent");
            settings.runtime_directory = Some(files.join("run"));
        },
        write_cage,
    );
    machine.serve_session_host(
        "undisclosed-host",
        SessionLocation::Cage,
        SESSION_HOST,
        PROGRAM,
    );
    let _live = machine.live_session(SID, "undisclosed-host", PROGRAM);
    let files = machine.files();
    let polls = Cell::new(0);
    // The time of the cores goes on, so that a CPU use can be told.
    let time_goes_on = || {
        polls.set(polls.get() + 1);
        files.stat(1000 + polls.get(), 9000 + polls.get());
    };

    let answer = machine
        .until(
            |answer| {
                time_goes_on();
                is_in_state(answer, SID, "ok")
            },
            "the figures of the session",
        )
        .await;
    assert_eq!(
        answer["sessions"]["list"],
        json!([{
            "sessionId": SID,
            "state": "ok",
            "cpuPercent": 0.0,
            "memoryBytes": 2 * 100 * 1024 + 1500,
        }])
    );

    let group_file = format!("cgroup/undisclosed-user.slice/libpod-{CONTAINER}.scope/cpu.stat");
    fs::remove_file(files.0.join(&group_file)).expect("the file of the group");
    let without_figures = machine
        .until(
            |answer| is_in_state(answer, SID, "cannot_be_read"),
            "a sample without the group's file",
        )
        .await;
    tokio::time::sleep(3 * SAMPLE_INTERVAL).await;
    files.write(&group_file, "usage_usec 5000\n");
    machine
        .until(
            |answer| {
                time_goes_on();
                is_in_state(answer, SID, "ok")
            },
            "the figures of the session again",
        )
        .await;

    let log = logged();
    let failure = format!("cannot read the container of session {SID}: ");
    let end = format!("the container of session {SID} can be read again");
    assert_eq!(log.matches(&failure).count(), 1);
    assert_eq!(log.matches(&end).count(), 1);
    let directory = files.0.to_str().expect("a UTF-8 path");
    for told in [answer.to_string(), without_figures.to_string(), log] {
        assert!(!told.contains("undisclosed"));
        assert!(!told.contains(CONTAINER));
        assert!(!told.contains(directory));
    }
    for told in [answer, without_figures] {
        assert!(!told.to_string().contains(&PROGRAM.to_string()));
        assert!(!told.to_string().contains(&SESSION_HOST.to_string()));
    }
    assert!(!files.0.join("podman-calls").exists());
    machine.stop().await;
}

/// A process that stands in for a session host, with a program below it.
struct StandIn {
    session_host: Child,
    program: Pid,
}

impl StandIn {
    /// A session host whose program is the shell script `program`.
    fn start(program: &str) -> Self {
        // It waits for its program, as a session host does.
        let mut session_host = Command::new("/bin/sh")
            .args(["-c", "/bin/sh -c \"$1\" & echo $!; wait", "sh", program])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("a stand-in session host");
        let output = session_host.stdout.take().expect("its output");
        let mut line = String::new();
        BufReader::new(output)
            .read_line(&mut line)
            .expect("the pid of its program");
        let pid = line.trim().parse().expect("a pid");
        Self {
            session_host,
            program: Pid::from_raw(pid).expect("a pid above 0"),
        }
    }

    fn session_host_pid(&self) -> u32 {
        self.session_host.id()
    }

    fn program_pid(&self) -> u32 {
        self.program.as_raw_pid().unsigned_abs()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        // The program first: its parent has not waited for it yet, so its pid is still its own.
        let _ = kill_process(self.program, Signal::KILL);
        let _ = self.session_host.kill();
        let _ = self.session_host.wait();
    }
}

/// Its messages tell nothing of the answer, which here has figures of the real machine.
#[tokio::test]
async fn a_busy_process_counts_for_its_own_session() {
    // Both end by themselves should the test be killed.
    let busy = StandIn::start("ulimit -t 60; while :; do :; done");
    let idle = StandIn::start("exec sleep 60");
    let machine = Machine::start_with(
        |config, files| config.control_sockets = Some(sockets_in(files)),
        |settings| {
            settings.stat_file = "/proc/stat".into();
            settings.meminfo_file = "/proc/meminfo".into();
            settings.proc_directory = "/proc".into();
        },
        |_| {},
    );
    let mut live = Vec::new();
    for (sid, stand_in) in [("busy", &busy), ("idle", &idle)] {
        machine.serve_session_host(
            sid,
            SessionLocation::Host,
            stand_in.session_host_pid(),
            stand_in.program_pid(),
        );
        live.push(machine.live_session(sid, sid, stand_in.program_pid()));
    }
    let cpu_percent = |answer: &Value, sid: &str| session(answer, sid)?["cpuPercent"].as_f64();

    let answer = machine
        .until(
            |answer| {
                cpu_percent(answer, "busy").is_some_and(|percent| percent > 0.0)
                    && cpu_percent(answer, "idle").is_some()
            },
            "the figures of both sessions",
        )
        .await;

    let is_busier = cpu_percent(&answer, "busy") > cpu_percent(&answer, "idle");
    assert!(is_busier, "the busy process counts for its own session");
    for sid in ["busy", "idle"] {
        let has_memory = session(&answer, sid)
            .and_then(|session| session["memoryBytes"].as_u64())
            .is_some_and(|bytes| bytes > 0);
        assert!(has_memory, "session {sid} has memory");
    }
    machine.stop().await;
}
