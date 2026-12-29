//! The sessions over made-up processes, control groups and records, with stand-in session hosts.

use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use board_session_host::Size;
use board_session_host::protocol::{self, Hello, Message, Role, SessionInfo, SessionKind};
use jiff::Timestamp;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::machine::{answer, sampler};
use crate::starting_fixture::Fixture;

const SECOND: Duration = Duration::from_secs(1);
const KIB: u64 = 1024;
const RECORD: &str = r#"{
  "version": 1,
  "wrapperPid": 48211,
  "wrapperStartTicks": 1234567,
  "containerId": "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "cgroupPath": "/user.slice/user-1000.slice/user@1000.service/agentcage.slice/libpod-0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0.scope"
}
"#;
const CONTAINER: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";
const OTHER_CONTAINER: &str = "a0b1c2d3e4f5a0b1c2d3e4f5a0b1c2d3a0b1c2d3e4f5a0b1c2d3e4f5a0b1c2d3";
/// The program of the session in a cage, which the record above is of.
const CAGE: ProcessKey = ProcessKey {
    pid: 48211,
    started: 1_234_567,
};
const CAGE_SESSION_HOST: u32 = 48210;

/// A machine of made-up files, and the boards of its sessions.
struct Machine {
    fixture: Fixture,
    files: TempDir,
    settings: Arc<MachineSettings>,
    sessions: Arc<Sessions>,
    earlier: Option<CpuCounters>,
    /// By session id.
    lifelines: HashMap<String, File>,
}

impl Machine {
    /// A machine without sessions, whose user started the program [`CAGE`] an hour ago.
    fn new() -> Self {
        let files = tempfile::tempdir().unwrap();
        let settings = MachineSettings {
            stat_file: files.path().join("stat"),
            meminfo_file: files.path().join("meminfo"),
            proc_directory: files.path().join("proc"),
            control_groups: files.path().join("cgroup"),
            runtime_directory: Some(files.path().join("run")),
            ..MachineSettings::default()
        };
        let records = files.path().join("run/agent-cage");
        for directory in [&settings.proc_directory, &settings.control_groups, &records] {
            fs::create_dir_all(directory).unwrap();
        }
        // Whatever the umask of the test is.
        fs::set_permissions(records, Permissions::from_mode(0o700)).unwrap();
        let machine = Self {
            fixture: Fixture::new(),
            files,
            settings: Arc::new(settings),
            sessions: Arc::default(),
            earlier: None,
            lifelines: HashMap::new(),
        };
        machine.counters(1000, 9000);
        machine.write("meminfo", "MemTotal: 16000 kB\nMemAvailable: 6000 kB\n");
        machine.cage_is_old(3600);
        machine
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.files.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn remove(&self, name: &str) {
        let path = self.files.path().join(name);
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }

    fn counters(&self, busy: u64, idle: u64) {
        self.write("stat", &format!("cpu {busy} 0 0 {idle} 0\n"));
    }

    fn cage_is_old(&self, seconds: u64) {
        let uptime = CAGE.started / ticks_per_second() + 1 + seconds;
        self.write("proc/uptime", &format!("{uptime}.00 1.00\n"));
    }

    /// A process that has used `ticks`.
    fn process(&self, pid: u32, parent: u32, started: u64, ticks: u64) {
        self.process_that_waited(pid, parent, started, ticks, 0);
    }

    /// A process that has used `ticks`, and waited for ended children that had used `waited`.
    fn process_that_waited(&self, pid: u32, parent: u32, started: u64, ticks: u64, waited: u64) {
        self.write(
            &format!("proc/{pid}/stat"),
            &format!(
                "{pid} (made up) S {parent} 1 1 0 -1 0 0 0 0 0 \
                 {ticks} 0 {waited} 0 20 0 1 0 {started} 0 0\n"
            ),
        );
    }

    fn memory(&self, pid: u32, kibibytes: u64) {
        self.write(
            &format!("proc/{pid}/smaps_rollup"),
            &format!("Pss: 9000 kB\nPss_Anon: {kibibytes} kB\nPss_Shmem: 0 kB\n"),
        );
    }

    /// A process with some memory for a session host, and one for its program.
    fn processes(&self, session_host: u32, program: ProcessKey) {
        self.process(session_host, 1, 500, 10);
        self.memory(session_host, 100);
        self.process(program.pid, session_host, program.started, 20);
        self.memory(program.pid, 200);
    }

    /// The control group of `container`, which has used the time of `ticks` ticks.
    fn group(&self, container: &str, ticks: u64) {
        let usec = ticks * 1_000_000 / ticks_per_second();
        let group = group_directory(container);
        self.write(
            &format!("{group}/cpu.stat"),
            &format!("usage_usec {usec}\n"),
        );
        self.write(&format!("{group}/memory.current"), "1024000\n");
        self.write(
            &format!("{group}/memory.stat"),
            "inactive_file 200000\nactive_file 24000\n",
        );
    }

    fn record(&self, text: &str) {
        let name = "run/agent-cage/container-48211.json";
        self.write(name, text);
        let mode = Permissions::from_mode(0o600);
        fs::set_permissions(self.files.path().join(name), mode).unwrap();
    }

    /// The board of a live session.
    fn board(&mut self, sid: &str, seq: i64, link: Option<Value>) {
        let mut board = json!({
            "version": 1,
            "seq": seq,
            "session": {"title": "Work"},
            "items": {},
            "deliveries": {},
        });
        if let Some(link) = link {
            board["link"] = link;
        }
        self.board_text(sid, &board.to_string());
    }

    fn board_text(&mut self, sid: &str, text: &str) {
        let boards = self.fixture.app.config.state_dir.join("boards");
        fs::create_dir_all(&boards).unwrap();
        fs::write(boards.join(format!("{sid}.json")), text).unwrap();
        // Taking the lock again would wait for the one held already.
        if !self.lifelines.contains_key(sid) {
            let held = self.fixture.hold_lifeline(sid);
            self.lifelines.insert(sid.to_owned(), held);
        }
    }

    /// A session host named `name` that answers every question.
    fn serve(
        &self,
        name: &str,
        location: SessionLocation,
        session_host: u32,
        program: u32,
    ) -> JoinHandle<()> {
        let name = name.parse().unwrap();
        let listener = UnixListener::bind(self.sockets().socket_path(&name)).unwrap();
        let info = SessionInfo {
            name: name.to_string(),
            kind: SessionKind::Claude,
            location,
            directory: "/work".to_owned(),
            program_pid: program,
            session_host_pids: vec![session_host, 1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: false,
            resumed_start: None,
        };
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                    .await
                    .unwrap();
                protocol::write_message(&mut stream, &Message::SessionInfo(info.clone()))
                    .await
                    .unwrap();
            }
        })
    }

    /// A live session on the host: its board, its session host `pid` and the program `pid + 1`.
    fn host_session(&mut self, sid: &str, name: &str, pid: u32) -> JoinHandle<()> {
        let program = ProcessKey {
            pid: pid + 1,
            started: 600,
        };
        self.processes(pid, program);
        self.board(sid, 1, Some(link(name, program.pid)));
        self.serve(name, SessionLocation::Host, pid, program.pid)
    }

    /// A live session as [`Self::host_session`] makes it, launched by the process `parent` of
    /// another session.
    fn nested_session(&mut self, sid: &str, name: &str, pid: u32, parent: u32) -> JoinHandle<()> {
        let answering = self.host_session(sid, name, pid);
        self.process(pid, parent, 500, 10);
        answering
    }

    /// A live session in a cage, whose program is [`CAGE`].
    fn cage_session(&mut self, sid: &str) -> JoinHandle<()> {
        self.processes(CAGE_SESSION_HOST, CAGE);
        self.board(sid, 1, Some(link("cage", CAGE.pid)));
        let location = SessionLocation::Cage;
        self.serve("cage", location, CAGE_SESSION_HOST, CAGE.pid)
    }

    fn sockets(&self) -> SocketDirectory {
        SocketDirectory::new(self.fixture.sockets.path().to_owned())
    }

    /// Has the session hosts of the live sessions asked.
    async fn confirm(&self) {
        self.sessions.list(&self.fixture.app).await;
        self.sessions
            .identities
            .confirm(Some(&self.sockets()), &self.settings.proc_directory)
            .await;
    }

    /// Takes a sample and gives what the board answers after it.
    async fn answer(&mut self) -> Value {
        let sample = sampler::take_sample(
            Arc::clone(&self.fixture.app),
            Arc::clone(&self.sessions),
            Arc::clone(&self.settings),
            self.earlier,
        )
        .await;
        let machine = &self.fixture.app.machine;
        self.earlier = machine.note(sample, self.earlier, Timestamp::UNIX_EPOCH);
        answer::build(&machine.ask())
    }

    async fn sample(&mut self) -> Value {
        self.answer().await["sessions"].take()
    }

    /// Takes a sample after all cores together had 1000 more ticks, 400 of them busy.
    async fn next_sample(&mut self) -> Value {
        let stat = fs::read_to_string(&self.settings.stat_file).unwrap();
        let mut figures = stat.split(' ').filter_map(|part| part.parse::<u64>().ok());
        let busy = figures.next().unwrap();
        let idle = figures.nth(2).unwrap();
        self.counters(busy + 400, idle + 600);
        self.sample().await
    }
}

fn ticks_per_second() -> u64 {
    rustix::param::clock_ticks_per_second()
}

fn link(name: &str, program: u32) -> Value {
    json!({"name": name, "programPid": program, "location": "host", "cwd": "/work"})
}

fn group_directory(container: &str) -> String {
    format!(
        "cgroup/user.slice/user-1000.slice/user@1000.service/agentcage.slice/\
         libpod-{container}.scope"
    )
}

fn measuring(sid: &str) -> Value {
    json!({"sessionId": sid, "state": "measuring"})
}

fn cannot_be_read(sid: &str) -> Value {
    json!({"sessionId": sid, "state": "cannot_be_read"})
}

fn states(sessions: &Value) -> Vec<&str> {
    let list = sessions["list"].as_array().unwrap();
    list.iter()
        .map(|session| session["state"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn two_samples_give_the_figures_of_each_session_and_of_the_rest() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "one", 100);
    machine.host_session("session-2", "two", 200);
    machine.cage_session("session-3");
    machine.record(RECORD);
    machine.group(CONTAINER, 1000);
    // Below no session host.
    machine.process(300, 1, 700, 50);
    machine.confirm().await;

    assert_eq!(
        machine.sample().await,
        json!({
            "state": "measuring",
            "list": [measuring("session-1"), measuring("session-2"), measuring("session-3")],
        })
    );

    machine.process(101, 100, 600, 20 + 50);
    // A child that started since, with memory of its own.
    let started = 10 * CAGE.started;
    machine.process(202, 201, started, 123);
    machine.memory(202, 50);
    machine.process(CAGE.pid, CAGE_SESSION_HOST, CAGE.started, 20 + 10);
    machine.group(CONTAINER, 1100);
    machine.process(300, 1, 700, 150);

    assert_eq!(
        machine.next_sample().await,
        json!({
            "state": "ok",
            "list": [
                {
                    "sessionId": "session-1",
                    "state": "ok",
                    "cpuPercent": 5.0,
                    "memoryBytes": 300 * KIB,
                },
                {
                    "sessionId": "session-2",
                    "state": "ok",
                    "cpuPercent": 12.3,
                    "memoryBytes": 350 * KIB,
                },
                {
                    "sessionId": "session-3",
                    "state": "ok",
                    "cpuPercent": 11.0,
                    "memoryBytes": 300 * KIB + 800_000,
                },
            ],
            "other": {
                "cpuPercent": 11.7,
                "memoryBytes": 10_000 * KIB - 950 * KIB - 800_000,
            },
        })
    );
}

#[tokio::test]
async fn the_time_of_an_inner_session_that_ended_stays_out_of_the_outer_one_and_of_the_rest() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "outer", 100);
    machine.process(102, 101, 700, 0);
    machine.nested_session("session-2", "inner", 200, 102);
    machine.process(201, 200, 600, 60_000);
    machine.confirm().await;
    machine.sample().await;
    let cpu = |sessions: &Value| {
        [
            &sessions["list"][0],
            &sessions["list"][1],
            &sessions["other"],
        ]
        .map(|figures| figures["cpuPercent"].as_f64())
    };

    machine.process(201, 200, 600, 60_300);
    // Of 1000 ticks the machine used 400 and the inner session 300.
    assert_eq!(
        cpu(&machine.next_sample().await),
        [Some(0.0), Some(30.0), Some(10.0)]
    );

    machine.remove("proc/200");
    machine.remove("proc/201");
    machine.process_that_waited(102, 101, 700, 0, 10 + 60_300);
    let sessions = machine.next_sample().await;
    assert_eq!(states(&sessions), ["ok", "cannot_be_read"]);
    assert_eq!(cpu(&sessions), [Some(0.0), None, Some(40.0)]);

    machine.process(101, 100, 600, 20 + 50);
    assert_eq!(
        cpu(&machine.next_sample().await),
        [Some(5.0), None, Some(35.0)]
    );
}

#[tokio::test]
async fn every_live_session_has_one_line_in_the_order_of_the_boards() {
    let mut machine = Machine::new();
    machine.host_session("session-3", "three", 100);
    machine.board("session-2", 1, None);
    machine.board_text("session-1", "not a board");
    // Nothing listens under this name.
    machine.board("session-4", 1, Some(link("four", 401)));
    machine.board("ended", 1, Some(link("ended", 501)));
    machine.lifelines.remove("ended");
    machine.fixture.remember_app();
    machine.confirm().await;
    machine.sample().await;

    let sessions = machine.next_sample().await;

    let sids: Vec<_> = sessions["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(|session| session["sessionId"].as_str().unwrap())
        .collect();
    assert_eq!(sids, ["session-1", "session-2", "session-3", "session-4"]);
    assert_eq!(
        states(&sessions),
        ["cannot_be_read", "cannot_be_read", "ok", "cannot_be_read"]
    );
}

#[tokio::test]
async fn a_session_whose_session_host_was_not_asked_yet_is_measuring() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "one", 100);

    let sessions = machine.sample().await;

    assert_eq!(sessions["list"], json!([measuring("session-1")]));
}

#[tokio::test]
async fn of_two_sessions_on_one_session_host_the_one_that_changed_last_has_the_usage() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "one", 100);
    machine.board("session-1", 7, Some(link("one", 101)));
    machine.board("session-2", 6, Some(link("one", 101)));
    machine.confirm().await;
    machine.sample().await;
    assert_eq!(
        states(&machine.next_sample().await),
        ["ok", "cannot_be_read"]
    );

    // The usage goes over without a new start, as the processes are the same.
    machine.board("session-2", 8, Some(link("one", 101)));
    assert_eq!(
        states(&machine.next_sample().await),
        ["cannot_be_read", "ok"]
    );
}

#[tokio::test]
async fn without_sessions_the_rest_is_the_whole_machine() {
    let mut machine = Machine::new();
    // Nothing of the processes is read, so it is not missed.
    machine.remove("proc");

    assert_eq!(
        machine.sample().await,
        json!({"state": "measuring", "list": []})
    );
    assert_eq!(
        machine.next_sample().await,
        json!({
            "state": "ok",
            "list": [],
            "other": {"cpuPercent": 40.0, "memoryBytes": 10_000 * KIB},
        })
    );
}

#[tokio::test]
async fn a_figure_of_the_rest_is_absent_without_that_of_the_machine() {
    let mut machine = Machine::new();
    machine.remove("meminfo");
    machine.sample().await;

    assert_eq!(
        machine.next_sample().await["other"],
        json!({"cpuPercent": 40.0})
    );
}

#[tokio::test]
async fn processes_that_cannot_be_read_leave_the_machine_its_own_values() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "one", 100);
    machine.confirm().await;
    machine.sample().await;
    machine.remove("proc");
    machine.counters(1400, 9600);

    let answer = machine.answer().await;

    assert_eq!(
        answer["sessions"],
        json!({"state": "not_available", "list": []})
    );
    assert_eq!(answer["cpu"]["percent"], json!(40.0));
    assert_eq!(answer["memory"]["usedBytes"], json!(10_000 * KIB));
}

#[tokio::test]
async fn after_processes_that_could_not_be_read_a_session_is_measured_anew() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "one", 100);
    machine.confirm().await;
    machine.sample().await;
    machine.remove("proc/uptime");
    assert_eq!(machine.next_sample().await["state"], "not_available");

    machine.cage_is_old(3600);
    machine.process(101, 100, 600, 20 + 900);
    assert_eq!(states(&machine.next_sample().await), ["measuring"]);

    machine.process(101, 100, 600, 20 + 900 + 50);
    let sessions = machine.next_sample().await;
    assert_eq!(sessions["list"][0]["cpuPercent"], json!(5.0));
}

#[tokio::test]
async fn a_session_whose_session_host_has_ended_cannot_be_read() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "one", 100);
    machine.confirm().await;
    machine.sample().await;
    assert_eq!(states(&machine.next_sample().await), ["ok"]);

    machine.remove("proc/100");

    let sessions = machine.next_sample().await;
    assert_eq!(sessions["list"], json!([cannot_be_read("session-1")]));
    assert_eq!(sessions["other"]["cpuPercent"], json!(40.0));
}

#[tokio::test]
async fn a_confirmed_session_is_read_while_its_session_host_does_not_answer() {
    let mut machine = Machine::new();
    let answering = machine.host_session("session-1", "one", 100);
    machine.confirm().await;
    answering.abort();
    machine.sample().await;

    machine.confirm().await;

    assert_eq!(states(&machine.next_sample().await), ["ok"]);
}

#[tokio::test]
async fn a_cage_without_a_valid_record_is_measuring_for_its_first_minute() {
    let version_2 = RECORD.replace("\"version\": 1", "\"version\": 2");
    for record in [None, Some(version_2)] {
        let mut machine = Machine::new();
        machine.cage_session("session-1");
        machine.group(CONTAINER, 1000);
        if let Some(record) = record {
            machine.record(&record);
        }
        machine.confirm().await;

        machine.cage_is_old(50);
        machine.sample().await;
        assert_eq!(states(&machine.next_sample().await), ["measuring"]);

        machine.cage_is_old(60);
        assert_eq!(states(&machine.next_sample().await), ["cannot_be_read"]);
    }
}

#[tokio::test]
async fn a_record_that_comes_late_gives_figures() {
    let mut machine = Machine::new();
    machine.cage_session("session-1");
    machine.group(CONTAINER, 1000);
    machine.confirm().await;
    machine.sample().await;
    assert_eq!(states(&machine.next_sample().await), ["cannot_be_read"]);

    machine.record(RECORD);

    assert_eq!(states(&machine.next_sample().await), ["measuring"]);
    assert_eq!(states(&machine.next_sample().await), ["ok"]);
}

#[tokio::test]
async fn without_a_runtime_directory_a_cage_cannot_be_read() {
    let mut machine = Machine::new();
    machine.settings = Arc::new(MachineSettings {
        runtime_directory: None,
        ..(*machine.settings).clone()
    });
    machine.cage_session("session-1");
    machine.host_session("session-2", "two", 200);
    machine.cage_is_old(5);
    machine.confirm().await;
    machine.sample().await;

    let sessions = machine.next_sample().await;

    assert_eq!(states(&sessions), ["cannot_be_read", "ok"]);
}

#[tokio::test]
async fn a_known_container_is_read_when_its_record_has_gone() {
    let mut machine = Machine::new();
    machine.cage_session("session-1");
    machine.record(RECORD);
    machine.group(CONTAINER, 1000);
    machine.confirm().await;
    machine.sample().await;

    machine.remove("run/agent-cage");

    assert_eq!(states(&machine.next_sample().await), ["ok"]);
    assert_eq!(states(&machine.next_sample().await), ["ok"]);
}

#[tokio::test]
async fn after_a_control_group_has_gone_the_record_is_read_again() {
    let mut machine = Machine::new();
    machine.cage_session("session-1");
    machine.record(RECORD);
    machine.group(CONTAINER, 1000);
    machine.confirm().await;
    machine.sample().await;
    assert_eq!(states(&machine.next_sample().await), ["ok"]);

    machine.remove(&group_directory(CONTAINER));
    assert_eq!(states(&machine.next_sample().await), ["cannot_be_read"]);

    machine.record(&RECORD.replace(CONTAINER, OTHER_CONTAINER));
    machine.group(OTHER_CONTAINER, 5000);
    assert_eq!(states(&machine.next_sample().await), ["measuring"]);

    machine.group(OTHER_CONTAINER, 5100);
    let sessions = machine.next_sample().await;
    assert_eq!(sessions["list"][0]["cpuPercent"], json!(10.0));
}

#[tokio::test]
async fn a_control_group_whose_files_cannot_be_read_gives_no_figures() {
    let mut machine = Machine::new();
    machine.cage_session("session-1");
    machine.record(RECORD);
    machine.group(CONTAINER, 1000);
    machine.confirm().await;
    machine.sample().await;

    machine.remove(&format!("{}/memory.stat", group_directory(CONTAINER)));
    assert_eq!(states(&machine.next_sample().await), ["cannot_be_read"]);

    machine.group(CONTAINER, 2000);
    assert_eq!(states(&machine.next_sample().await), ["measuring"]);
    assert_eq!(states(&machine.next_sample().await), ["ok"]);
}

#[tokio::test]
async fn the_last_memory_is_given_until_its_next_reading() {
    let mut machine = Machine::new();
    machine.host_session("session-1", "one", 100);
    machine.confirm().await;
    machine.sample().await;
    // As a slow reading leaves it.
    machine.sessions.lock().findings.samples_until_memory = 2;
    machine.memory(101, 500);
    machine.host_session("session-2", "two", 200);
    machine.confirm().await;

    let memory = |sessions: &Value, index: usize| sessions["list"][index]["memoryBytes"].clone();
    let first = machine.next_sample().await;
    assert_eq!(memory(&first, 0), json!(300 * KIB));

    // The session that is new has its memory by its second sample all the same.
    let second = machine.next_sample().await;
    assert_eq!(memory(&second, 0), json!(300 * KIB));
    assert_eq!(memory(&second, 1), json!(300 * KIB));

    let third = machine.next_sample().await;
    assert_eq!(memory(&third, 0), json!(600 * KIB));
}

/// Runs the loop of the machine for as long as `test` takes.
async fn while_sampling(
    machine: &Machine,
    settings: MachineSettings,
    test: impl Future<Output = ()>,
) {
    let sampling = sampler::run_with(
        Arc::clone(&machine.fixture.app),
        Arc::clone(&machine.sessions),
        settings,
        CancellationToken::new(),
    );
    tokio::select! {
        () = sampling => panic!("the sampling ended"),
        () = test => {}
    }
}

#[tokio::test(start_paused = true)]
async fn a_session_host_that_does_not_answer_delays_no_sample() {
    let mut machine = Machine::new();
    machine.board("session-1", 1, Some(link("app", 4242)));
    // Connections to it are taken, and never answered.
    let _silent = machine.fixture.listen_as_app();
    let begun = tokio::time::Instant::now();
    let samples = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&samples);
    let settings = MachineSettings {
        sample_interval: SECOND,
        clock: Arc::new(move || {
            noted.lock().unwrap().push(begun.elapsed().as_secs());
            Timestamp::UNIX_EPOCH
        }),
        ..(*machine.settings).clone()
    };
    let app = &machine.fixture.app;

    while_sampling(&machine, settings, async {
        app.machine.ask();
        tokio::time::sleep(SECOND / 2).await;
        let answer = answer::build(&app.machine.ask());
        assert_eq!(answer["sessions"]["list"], json!([measuring("session-1")]));

        tokio::time::sleep(4 * SECOND).await;
        let answer = answer::build(&app.machine.ask());
        assert_eq!(
            answer["sessions"]["list"],
            json!([cannot_be_read("session-1")])
        );
    })
    .await;

    assert_eq!(*samples.lock().unwrap(), [0, 1, 2, 3, 4]);
}

#[tokio::test]
async fn after_a_pause_a_session_is_measuring_first() {
    let mut machine = Machine::new();
    let answering = machine.cage_session("session-1");
    machine.record(RECORD);
    machine.group(CONTAINER, 1000);
    machine.confirm().await;
    // What is known of it outlasts the pause.
    answering.abort();
    tokio::time::pause();
    let stat_file = machine.settings.stat_file.clone();
    let samples = AtomicU64::new(1);
    let settings = MachineSettings {
        sample_interval: SECOND,
        asked_for: 2 * SECOND,
        // Lets the time of the cores go on after each sample.
        clock: Arc::new(move || {
            let sample = samples.fetch_add(1, Ordering::Relaxed);
            let text = format!(
                "cpu {} 0 0 {} 0\n",
                1000 + sample * 400,
                9000 + sample * 600
            );
            fs::write(&stat_file, text).unwrap();
            Timestamp::UNIX_EPOCH
        }),
        ..(*machine.settings).clone()
    };
    let app = &machine.fixture.app;
    let ask = || answer::build(&app.machine.ask())["sessions"].take();

    while_sampling(&machine, settings, async {
        ask();
        tokio::time::sleep(SECOND * 3 / 2).await;
        assert_eq!(states(&ask()), ["ok"]);
        machine.remove("run/agent-cage");

        tokio::time::sleep(10 * SECOND).await;
        assert_eq!(ask(), json!({"state": "measuring", "list": []}));

        tokio::time::sleep(SECOND / 2).await;
        assert_eq!(
            ask(),
            json!({"state": "measuring", "list": [measuring("session-1")]})
        );
        tokio::time::sleep(SECOND).await;
        assert_eq!(states(&ask()), ["ok"]);
    })
    .await;
}
