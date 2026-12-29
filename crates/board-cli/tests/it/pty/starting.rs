//! A board server on the stand-in desktop, as the tests of a start session drive it: the programs
//! of a started session are recording stand-ins, and the requests the desktop got are checked
//! against the only ones a start may send.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::linked::{LAUNCH_SIZE, command_on_board};
use super::{
    ASKED_SESSION_ID, Desktop, PATIENCE, Running, START_SESSION, Terminal, path_arg, wait_until,
};
use crate::common::Board;

pub const SECOND_OUTPUT: &str = "DP-3";
pub const TERMINAL: &str = "alacritty -e ";
/// How long a start may take when the server waits for a timeout of its own, which is 15 seconds
/// for the window and for the session host, before it answers.
const SLOW_START: Duration = Duration::from_secs(40);
/// What the stand-in of [`Starting::ask_before_registering`] asks.
pub const QUESTION: &str = "QUESTION: trust? y/n";

/// What a recording stand-in saw when the session host ran it.
#[derive(Debug, PartialEq, Eq)]
pub struct Recorded {
    /// The directory it ran in.
    pub directory: String,
    pub arguments: Vec<String>,
}

/// A board server on a stand-in desktop whose cage work root is `<projects>/work`, and whose
/// started sessions run recording stand-ins.
pub struct Starting {
    pub desktop: Desktop,
    pub board: Board,
    projects: TempDir,
    pub reports: TempDir,
}

impl Starting {
    pub fn new(settings: &[(&str, &str)]) -> Self {
        Self::on(Desktop::new(), settings)
    }

    /// Like [`Starting::new`], on `desktop`.
    pub fn on(mut desktop: Desktop, settings: &[(&str, &str)]) -> Self {
        let projects = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a projects directory");
        let work = projects.path().join("work");
        fs::create_dir(&work).expect("the work root");
        let work = canonical(&work);
        let mut all = vec![("AGENT_BOARD_CAGE_WORK_ROOTS", path_arg(&work))];
        all.extend_from_slice(settings);
        let board = desktop.serve_board(&all);
        desktop
            .sandbox
            .run_binary(board.checkout().join(".bin/agent-board"));
        Self {
            desktop,
            board,
            projects,
            reports: TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a report directory"),
        }
    }

    /// A directory under the cage's work root.
    pub fn directory_in_work_root(&self, name: &str) -> PathBuf {
        self.directory("work", name)
    }

    /// A directory the cage does not reach by itself.
    pub fn directory_outside_work_roots(&self, name: &str) -> PathBuf {
        self.directory("elsewhere", name)
    }

    fn directory(&self, root: &str, name: &str) -> PathBuf {
        let directory = self.projects.path().join(root).join(name);
        fs::create_dir_all(&directory).expect("the session's directory");
        canonical(&directory)
    }

    /// Replaces the program `program` with a stand-in that records where it ran and what it was
    /// given, and stays running as a session does.
    pub fn record(&self, program: &str) {
        let record = self.reports.path().join(program);
        self.desktop.sandbox.stand_in(
            program,
            &format!(
                "#!/bin/sh\n\
                 record='{record}'\n\
                 printf '%s\\0' \"$(pwd -P)\" \"$#\" \"$@\" >\"$record.partial\"\n\
                 /bin/mv \"$record.partial\" \"$record\"\n\
                 exec /bin/sleep 600\n",
                record = record.display()
            ),
        );
    }

    /// Replaces `claude` with a stand-in that asks [`QUESTION`] before it reports the session, as
    /// Claude Code does before it runs any hook, and records every key and every change of size it
    /// gets, one to a line. On `y` it reports the session `session_id`, prints `REGISTERED` and
    /// goes on; on `n` it exits with status 3; any other key it prints as `heard:` and the key in
    /// hex. It ends by itself once its records are removed.
    pub fn ask_before_registering(&self, session_id: &str) {
        self.desktop.sandbox.stand_in(
            "claude",
            &format!(
                "#!/bin/sh\n\
                 {START_SESSION}\
                 keys='{keys}'\n\
                 sizes='{sizes}'\n\
                 trap 'resized=1' WINCH\n\
                 /bin/stty raw -echo min 0 time 1\n\
                 : >\"$keys\"\n\
                 printf '{QUESTION}'\n\
                 while [ -e \"$keys\" ]; do\n\
                   if [ -n \"$resized\" ]; then resized=; /bin/stty size >>\"$sizes\"; fi\n\
                   key=$(/bin/dd bs=1 count=1 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \\n')\n\
                   [ -n \"$key\" ] || continue\n\
                   printf '%s\\n' \"$key\" >>\"$keys\"\n\
                   case $key in\n\
                     79)\n\
                       start_session {session_id}\n\
                       printf REGISTERED ;;\n\
                     6e) exit 3 ;;\n\
                     *) printf 'heard:%s' \"$key\" ;;\n\
                   esac\n\
                 done\n",
                keys = self.keys_record().display(),
                sizes = self.sizes_record().display(),
            ),
        );
    }

    /// Replaces `claude` with a stand-in that reports the session `session_id`, records everything
    /// it is typed from its very start on, and then sends the events of [`Starting::send_event`]
    /// until [`Starting::end_program`].
    pub fn register(&self, session_id: &str) {
        self.stand_in_that_registers("", session_id);
    }

    /// Like [`Starting::register`], for the session the stand-in is given with `--resume`, or
    /// `other` in its place.
    pub fn register_resumed(&self, other: Option<&str>) {
        self.stand_in_that_registers(
            "while [ \"$1\" != --resume ]; do shift; done\n",
            other.unwrap_or("$2"),
        );
    }

    /// `sid` is what the shell makes the session id of, after it has run `before`.
    fn stand_in_that_registers(&self, before: &str, sid: &str) {
        // The loop stays the program itself: a shell between it and its hooks would be taken for a
        // Claude Code of its own. A shell gives what it runs in the background no terminal by
        // itself, hence the copy of its input.
        self.desktop.sandbox.stand_in(
            "claude",
            &format!(
                "#!/bin/sh\n\
                 {START_SESSION}\
                 /bin/stty raw -echo\n\
                 [ -p '{orders}' ] || /usr/bin/mkfifo '{orders}'\n\
                 exec 5<&0 6<>'{orders}'\n\
                 /bin/cat <&5 >'{typed}' &\n\
                 exec 5<&-\n\
                 printf '\\033[?2004h'\n\
                 {before}\
                 start_session \"{sid}\"\n\
                 while IFS= read -r input <&6 && [ -n \"$input\" ]; do send_event \"$input\"; done\n",
                orders = self.orders().display(),
                typed = self.typed_record().display(),
            ),
        );
    }

    /// Has the stand-in of [`Starting::register`] run the command of its start for the hook input
    /// `input`, once it has carried out what it was told before.
    pub fn send_event(&self, input: &Value) {
        self.order(&input.to_string());
    }

    /// Has the stand-in of [`Starting::register`] end.
    pub fn end_program(&self) {
        self.order("");
    }

    fn order(&self, line: &str) {
        // Opened for reading as well, a named pipe never waits for its other end.
        let mut orders = OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.orders())
            .expect("the pipe of the orders");
        // In one piece, as the pipe keeps nothing once nobody has it open.
        orders
            .write_all(format!("{line}\n").as_bytes())
            .expect("an order is given");
    }

    fn orders(&self) -> PathBuf {
        self.reports.path().join("orders")
    }

    /// What was typed into the stand-in of [`Starting::register`].
    pub fn typed(&self) -> String {
        fs::read_to_string(self.typed_record()).unwrap_or_default()
    }

    fn typed_record(&self) -> PathBuf {
        self.reports.path().join("typed")
    }

    /// Writes the board and the conversation of the session [`ASKED_SESSION_ID`], which ran in
    /// `directory` and has ended.
    pub fn write_ended(&self, location: &str, directory: &Path) {
        let file = self.board.board_file(ASKED_SESSION_ID);
        fs::create_dir_all(file.parent().expect("the boards directory")).expect("the directory");
        let record = json!({
            "version": 1,
            "seq": 1,
            "session": {"title": "Work", "archived": false},
            "items": {},
            "deliveries": {},
            "link": {
                "name": "earlier",
                "programPid": 1,
                "location": location,
                "cwd": path_arg(directory),
            },
        });
        fs::write(file, record.to_string()).expect("the board file");
        self.write_conversation();
    }

    /// Like [`Starting::write_ended`], for a session that was paused before it ended.
    pub fn write_paused(&self, location: &str, directory: &Path) {
        self.write_ended(location, directory);
        let file = self.board.board_file(ASKED_SESSION_ID);
        let mut board: Value =
            serde_json::from_slice(&fs::read(&file).expect("the board")).expect("JSON");
        board["session"]["pause"] = json!({
            "askedAt": "2025-12-15T07:00:00.000Z",
            "forced": false,
            "everTyped": true,
            "workedAgain": false,
            "pausedAt": "2025-12-15T07:01:00.000Z",
        });
        fs::write(&file, board.to_string()).expect("the board file");
    }

    /// Writes the conversation of the session [`ASKED_SESSION_ID`].
    pub fn write_conversation(&self) {
        let project = self
            .board
            .home()
            .join(".claude/projects/-elsewhere-harbor-app");
        fs::create_dir_all(&project).expect("a project directory");
        let line = json!({
            "type": "custom-title",
            "customTitle": "Work",
            "sessionId": ASKED_SESSION_ID,
        });
        fs::write(
            project.join(format!("{ASKED_SESSION_ID}.jsonl")),
            format!("{line}\n"),
        )
        .expect("a transcript");
    }

    /// Starts the session [`ASKED_SESSION_ID`] again where `body` says and returns the launcher's
    /// name.
    pub fn resume(&self, body: &Value) -> String {
        let reply = self
            .board
            .post_over_the_owners_channel(&resumed_start_path(), body);
        reply["name"].as_str().expect("a name").to_owned()
    }

    /// The record of the keys the stand-in of [`Starting::ask_before_registering`] got.
    pub fn keys_record(&self) -> PathBuf {
        self.reports.path().join("keys")
    }

    /// The record of the sizes the stand-in of [`Starting::ask_before_registering`] was told.
    pub fn sizes_record(&self) -> PathBuf {
        self.reports.path().join("sizes")
    }

    /// Launches a session `name` in `directory` from a terminal of its own, as the user does at
    /// the desk, without the board server starting it.
    pub fn launch_at_desk(&self, name: &str, directory: &Path) -> (Terminal, Running) {
        self.launch_at_desk_reporting_to(self.board.port, name, directory)
    }

    /// Like [`Starting::launch_at_desk`], for a session that finds the board on `port`.
    pub fn launch_at_desk_reporting_to(
        &self,
        port: u16,
        name: &str,
        directory: &Path,
    ) -> (Terminal, Running) {
        let terminal = Terminal::new(LAUNCH_SIZE);
        let mut command = command_on_board(
            &self.desktop.sandbox,
            &self.board,
            &terminal,
            vec!["launch", "--name", name, "--host", "--"],
        );
        command
            .current_dir(directory)
            .env("AGENT_BOARD_PORT", port.to_string());
        let launcher = Running::spawn(command);
        (terminal, launcher)
    }

    /// Posts a start and returns the reply. Whatever the start asked of the window manager, it
    /// never asked for more than switching, spawning and focusing the window that had the focus.
    pub fn start(&self, request: &Value) -> (u16, Value) {
        self.watching_the_window_manager(|| {
            self.board
                .http("POST", "/api/start", Some(request))
                .expect("the board answers")
        })
    }

    /// Like [`Starting::start`], for a start that may wait for one of the server's own timeouts
    /// before it answers.
    pub fn start_slowly(&self, request: &Value) -> (u16, Value) {
        self.watching_the_window_manager(|| post_start(self.board.port, request))
    }

    fn watching_the_window_manager(&self, ask: impl FnOnce() -> (u16, Value)) -> (u16, Value) {
        let focused_before = self.desktop.focused_window();
        let reply = ask();
        assert_only_known_requests(&self.desktop.umbriel_requests(), focused_before.as_deref());
        reply
    }

    /// Starts a session and returns its name; the start must not have warned.
    pub fn start_cleanly(&self, request: &Value) -> String {
        let (status, reply) = self.start(request);
        assert_eq!(status, 200, "{reply}");
        assert_eq!(
            reply.as_object().map(serde_json::Map::len),
            Some(1),
            "{reply}"
        );
        reply["name"].as_str().expect("a name").to_owned()
    }

    /// What the stand-in `program` recorded, once it has run.
    pub fn recorded(&self, program: &str) -> Recorded {
        let record = self.reports.path().join(program);
        wait_until(|| record.exists(), PATIENCE, &format!("{program} to run"));
        let bytes = fs::read(&record).expect("the record");
        let mut words: Vec<String> = bytes
            .split(|&byte| byte == 0)
            .map(|word| String::from_utf8_lossy(word).into_owned())
            .collect();
        words.pop();
        let directory = words.remove(0);
        let count: usize = words.remove(0).parse().expect("a count of arguments");
        assert_eq!(words.len(), count, "{words:?}");
        Recorded {
            directory,
            arguments: words,
        }
    }

    /// The only command the terminal ran: the words it was given, `-e` included.
    pub fn terminal_words(&self) -> Vec<String> {
        let calls = self.desktop.terminal_calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        calls[0].words.clone()
    }

    /// The words the terminal is expected to be given for a start.
    pub fn launcher_words(
        &self,
        location: &str,
        name: &str,
        directory: &Path,
        program_arguments: &[&str],
    ) -> Vec<String> {
        let launcher = self.board.entry();
        [
            "-e",
            path_arg(&launcher),
            "launch",
            location,
            "--name",
            name,
        ]
        .into_iter()
        .chain(["--cwd", path_arg(directory), "--"])
        .chain(program_arguments.iter().copied())
        .map(str::to_owned)
        .collect()
    }
}

/// Where the session [`ASKED_SESSION_ID`] is started again.
pub fn resumed_start_path() -> String {
    format!("sessions/{ASKED_SESSION_ID}/resumed-start")
}

/// Posts a start to the board on `port` and waits for the reply as long as a slow start may take.
/// It needs no [`Board`], which a thread of a test cannot share.
pub fn post_start(port: u16, request: &Value) -> (u16, Value) {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(SLOW_START))
            .build(),
    );
    let mut response = agent
        .post(format!("http://127.0.0.1:{port}/api/start"))
        .header("Content-Type", "application/json")
        .send(request.to_string())
        .expect("the board answers");
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().expect("an answer");
    (status, serde_json::from_str(&text).expect("a JSON answer"))
}

/// Posts a start to the board on `port` without waiting for the reply. Dropping the returned
/// connection ends it, as a page does that is closed or reloaded while its start is under way.
pub fn post_start_unanswered(port: u16, request: &Value) -> TcpStream {
    let body = request.to_string();
    let mut connection = TcpStream::connect(("127.0.0.1", port)).expect("the board listens");
    write!(
        connection,
        "POST /api/start HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .expect("the request is sent");
    connection
}

pub fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).expect("a canonical path")
}

pub fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

pub fn switch(index: u32, output: &str) -> Vec<String> {
    words(&[
        "workspace-switch",
        "--index",
        &index.to_string(),
        "--output",
        output,
    ])
}

pub fn focus(window: &str) -> Vec<String> {
    words(&["window-focus", window])
}

fn assert_only_known_requests(requests: &[Vec<String>], focused_before: Option<&str>) {
    for request in requests {
        match request.first().map(String::as_str) {
            Some("workspace-switch" | "spawn") => {}
            Some("window-focus") => assert_eq!(
                request.get(1..),
                focused_before
                    .map(|window| vec![window.to_owned()])
                    .as_deref(),
                "{requests:?}"
            ),
            _ => panic!("an unexpected request to the window manager: {requests:?}"),
        }
    }
}

/// The requests with the spawn's command line, which must be one argument, replaced by `SPAWN`;
/// the command line is returned.
pub fn separate_spawn(requests: &[Vec<String>]) -> (Vec<Vec<String>>, String) {
    let mut line = None;
    let others = requests
        .iter()
        .map(|request| {
            if request.first().map(String::as_str) != Some("spawn") {
                return request.clone();
            }
            assert_eq!(request.len(), 2, "{requests:?}");
            assert!(line.replace(request[1].clone()).is_none(), "{requests:?}");
            words(&["spawn"])
        })
        .collect();
    (others, line.expect("a spawn request"))
}

/// Asserts the exact requests of a start, the spawn being one request that carries the whole
/// command line of the terminal.
pub fn assert_requests(desktop: &Desktop, terminal_words: &[String], expected: &[Vec<String>]) {
    let (requests, line) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(requests, expected, "{line}");
    assert!(line.starts_with(TERMINAL), "{line}");
    for word in terminal_words.iter().skip(1) {
        assert!(line.contains(word.as_str()), "{word} is not in {line}");
    }
}
