//! A board server linking sessions to the controllable sessions they run in, end to end: real
//! session hosts running stand-in programs, a real board server, and the hook commands that report a
//! session, as the sessions run them.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::common::{self, Output};
use crate::pty::{
    FakeSessionHost, LinkedWorld, Location, PATIENCE, Running, START_SESSION, Terminal, path_arg,
    report_dir, session_info_on_the_wire, wait_until,
};
use board_core::json::to_file_text;
use board_core::store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;

const FIRST: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const SECOND: &str = "2b9a6d10-5c3e-4f71-a8d2-6e4b0c9f1a35";
const THIRD: &str = "c0ffee00-1234-4abc-9def-0123456789ab";
const FOURTH: &str = "5e8c4b72-91a3-4d06-b7f5-3a2c8d1e6f90";
const REPORTED_CWD: &str = "/home/user/code/api";

/// The program of every session host: it records its process id, its working directory and the
/// process id of a child it starts, and starts its session as Claude Code does when it is given a
/// session id. It runs until it is told to stop, or until its report directory is gone, so that a failed test leaves nothing behind.
fn program() -> String {
    format!(
        "#!/bin/sh\n\
         {START_SESSION}\
         dir=$1\n\
         sid=$2\n\
         sleep 300 &\n\
         child=$!\n\
         pwd >\"$dir/cwd\"\n\
         echo \"$child\" >\"$dir/descendant\"\n\
         if [ -n \"$sid\" ]; then\n\
           start_session \"$sid\" >\"$dir/stdout\" 2>\"$dir/stderr\"\n\
           echo \"$?\" >\"$dir/status\"\n\
         fi\n\
         echo \"$$\" >\"$dir/pid\"\n\
         while [ -d \"$dir\" ] && [ ! -e \"$dir/stop\" ]; do sleep 0.05; done\n\
         kill \"$child\"\n\
         exit 0\n"
    )
}

/// The linked world, whose session hosts run [`program`].
struct World {
    linked: LinkedWorld,
}

fn world() -> World {
    let linked = LinkedWorld::new();
    for name in ["claude", "claude-cage"] {
        linked.sandbox.stand_in(name, &program());
    }
    World { linked }
}

impl World {
    /// Starts a controllable session whose program only waits to be reported by the test.
    fn start(&self, name: &str, location: Location) -> Launched {
        self.launch(name, location, &[])
    }

    /// Starts a controllable session on the host whose program reports itself as `sid`, and
    /// waits until it has.
    fn start_reporting(&self, name: &str, sid: &str) -> Launched {
        let launched = self.launch(name, Location::Host, &[sid]);
        launched.report("status");
        launched
    }

    fn launch(&self, name: &str, location: Location, args: &[&str]) -> Launched {
        let reports = report_dir();
        let mut program_args = vec![path_arg(reports.path())];
        program_args.extend_from_slice(args);
        let (terminal, process) = self
            .linked
            .start(name, location, reports.path(), &program_args);
        let launched = Launched {
            reports,
            _terminal: Some(terminal),
            launcher: process,
        };
        launched.report("pid");
        launched
    }

    /// Starts a session host whose program is a shell, without a terminal. The shell is
    /// [`program`] too, so it has a child of its own.
    fn start_shell(&self, name: &str) -> Launched {
        let sandbox = &self.linked.sandbox;
        sandbox.stand_in("stand-in-shell", &program());
        let reports = report_dir();
        let mut command = sandbox.command(["launch-shell", "--name", name, "--cwd"]);
        command
            .arg(reports.path())
            .args(["--", "stand-in-shell", path_arg(reports.path())])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let launched = Launched {
            launcher: Running::spawn(command),
            reports,
            _terminal: None,
        };
        launched.report("pid");
        launched
    }

    /// Runs the `SessionStart` hook that reports session `sid` from a session in a cage whose
    /// wrapper has the process id `host_pid` on the host.
    fn register(&self, sid: &str, host_pid: &str) {
        self.hook("SessionStart", sid, host_pid);
    }

    /// Runs the `SessionEnd` hook of that session.
    fn ended(&self, sid: &str, host_pid: &str) {
        self.hook("SessionEnd", sid, host_pid);
    }

    /// Runs `event` as the hook set does for `event_name`, cut off from the test run's
    /// processes, and checks that it says nothing and succeeds.
    fn hook(&self, event_name: &str, sid: &str, host_pid: &str) {
        let input = json!({"session_id": sid, "cwd": REPORTED_CWD, "hook_event_name": event_name})
            .to_string();
        let output = self.linked.board.sb_detached(
            &["event", "api"],
            &input,
            &[
                ("AGENT_CAGE", "1"),
                ("AGENT_CAGE_HOST_PID", host_pid),
                ("CLAUDE_AGENT_BOARD_PROGRAM_PID", host_pid),
            ],
        );
        assert_eq!(output, Output::of(0, ""));
    }

    /// The `registration` entries of the event log, oldest first, without their times.
    fn registrations(&self) -> Vec<Value> {
        self.linked
            .board
            .events(Some("registration"))
            .into_iter()
            .map(|mut entry| {
                let fields = entry.as_object_mut().expect("an event object");
                assert!(fields["at"].is_string(), "{fields:?}");
                let keys: Vec<_> = fields.keys().take(2).collect();
                assert_eq!(keys, ["at", "event"]);
                fields.shift_remove("at");
                entry
            })
            .collect()
    }

    /// The board file of the session, which the server wrote.
    fn board_file(&self, sid: &str) -> Value {
        let text = fs::read_to_string(self.linked.board.board_file(sid)).expect("the board file");
        serde_json::from_str(&text).expect("a JSON board file")
    }

    fn board_text(&self, sid: &str) -> Vec<u8> {
        fs::read(self.linked.board.board_file(sid)).expect("the board file")
    }

    fn lifeline_file(&self, sid: &str) -> PathBuf {
        Store::new(self.linked.board.state()).lifeline_file(sid)
    }

    /// Starts a lifeline for `sid` that follows a process of the test's own, and waits until it
    /// holds the session live.
    fn hold_lifeline(&self, sid: &str) -> HeldLifeline {
        let mut followed = Command::new("sleep")
            .arg("300")
            .stdin(Stdio::null())
            .spawn()
            .expect("sleep runs");
        let lifeline = self
            .linked
            .board
            .command(&["lifeline", sid, &followed.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|error| {
                let _ = followed.kill();
                let _ = followed.wait();
                panic!("the lifeline did not start: {error}");
            });
        let held = HeldLifeline { followed, lifeline };
        let store = Store::new(self.linked.board.state());
        wait_until(
            || store.is_live(sid).unwrap_or(false),
            PATIENCE,
            &format!("the lifeline of {sid} to hold it live"),
        );
        held
    }

    fn assert_live(&self, sid: &str, lifeline: &mut HeldLifeline) {
        lifeline.assert_running();
        assert!(
            self.lifeline_file(sid).exists(),
            "{sid} has no lifeline file"
        );
        let view = self.linked.board.show(sid);
        assert_eq!(view["live"], true, "{view}");
    }

    /// Checks that the session was released and its board was bare: nothing of it is left.
    fn assert_released(&self, sid: &str, lifeline: &mut HeldLifeline) {
        assert!(
            !self.linked.board.board_file(sid).exists(),
            "the board of {sid} is still there"
        );
        self.assert_lifeline_ended(sid, lifeline);
        self.assert_not_in_poll(sid);
    }

    fn assert_lifeline_ended(&self, sid: &str, lifeline: &mut HeldLifeline) {
        assert!(
            !self.lifeline_file(sid).exists(),
            "{sid} still has its lifeline file"
        );
        lifeline.wait_until_exited();
    }

    /// The ids of both lists of the poll.
    fn poll_ids(&self) -> BTreeSet<String> {
        let poll = self.linked.board.api("GET", "board", None);
        ["sessions", "unreadable"]
            .into_iter()
            .flat_map(|list| poll[list].as_array().expect("a list").clone())
            .map(|entry| entry["id"].as_str().expect("an id").to_owned())
            .collect()
    }

    /// The `moved` of the poll, which must be an object.
    fn moved(&self) -> Value {
        let poll = self.linked.board.api("GET", "board", None);
        assert!(poll["moved"].is_object(), "{poll}");
        poll["moved"].clone()
    }

    /// The entry of the session in the list of the poll that holds the readable sessions.
    fn poll_entry(&self, sid: &str) -> Option<Value> {
        let poll = self.linked.board.api("GET", "board", None);
        poll["sessions"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|entry| entry["id"] == sid)
            .cloned()
    }

    fn assert_not_in_poll(&self, sid: &str) {
        let poll = self.linked.board.api("GET", "board", None);
        for list in ["sessions", "unreadable"] {
            let entries = poll[list].as_array().expect("a list");
            assert!(
                entries.iter().all(|entry| entry["id"] != sid),
                "{sid} is in the {list} of the poll: {poll}"
            );
        }
    }

    /// Checks that the board of `sid` is what it was in `before` but for its link and its seq.
    fn assert_only_link_and_seq_changed(&self, sid: &str, before: &Value) {
        let after = self.board_file(sid);
        let mut expected = before.clone();
        expected
            .as_object_mut()
            .expect("a board object")
            .remove("link");
        expected["seq"] = after["seq"].clone();
        assert_eq!(
            String::from_utf8(self.board_text(sid)).expect("UTF-8 board file"),
            to_file_text(&expected)
        );
    }

    fn registry_file(&self, sid: &str) -> PathBuf {
        self.linked
            .board
            .state()
            .join("sessions")
            .join(format!("{sid}.json"))
    }

    fn assert_linked(
        &self,
        sid: &str,
        name: &str,
        program_pid: u32,
        location: Location,
        cwd: &str,
    ) {
        assert_eq!(
            self.board_file(sid)["link"],
            json!({
                "name": name,
                "programPid": program_pid,
                "location": location.text(),
                "cwd": cwd,
                "takesDeliveries": true,
            })
        );
        let view = self.linked.board.show(sid);
        assert_eq!(view["controllable"], true, "{view}");
        assert_eq!(view["location"], location.text(), "{view}");
        assert_eq!(view["cwd"], cwd, "{view}");
    }

    fn assert_not_linked(&self, sid: &str) {
        assert!(
            self.board_file(sid).get("link").is_none(),
            "{sid} holds a link"
        );
        let view = self.linked.board.show(sid);
        assert_eq!(view["controllable"], false, "{view}");
        assert!(view.get("location").is_none(), "{view}");
        assert!(view.get("cwd").is_none(), "{view}");
    }
}

/// A lifeline of the board for a session, following a process that only this test ends. Both
/// processes end with the value.
struct HeldLifeline {
    followed: Child,
    lifeline: Child,
}

impl HeldLifeline {
    fn assert_running(&mut self) {
        let status = self.lifeline.try_wait().expect("the lifeline is polled");
        assert!(status.is_none(), "the lifeline exited: {status:?}");
    }

    fn wait_until_exited(&mut self) {
        wait_until(
            || {
                self.lifeline
                    .try_wait()
                    .expect("the lifeline is polled")
                    .is_some()
            },
            PATIENCE,
            "the lifeline to exit",
        );
    }
}

impl Drop for HeldLifeline {
    fn drop(&mut self) {
        for child in [&mut self.lifeline, &mut self.followed] {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A session started on a terminal of its own, or a shell, which has none.
struct Launched {
    /// What the program wrote about itself, one file each.
    reports: TempDir,
    _terminal: Option<Terminal>,
    launcher: Running,
}

impl Launched {
    /// What the program wrote to the report `name`, once it has.
    fn report(&self, name: &str) -> String {
        let path = self.reports.path().join(name);
        let mut content = String::new();
        wait_until(
            || {
                content = fs::read_to_string(&path).unwrap_or_default();
                content.ends_with('\n')
            },
            PATIENCE,
            &format!("the program to write {name}"),
        );
        content.trim_end().to_owned()
    }

    fn pid_report(&self, name: &str) -> u32 {
        self.report(name).parse().expect("a process id")
    }

    /// The process id of the program the session host runs.
    fn program_pid(&self) -> u32 {
        self.pid_report("pid")
    }

    /// The process id of a child of the program.
    fn descendant_pid(&self) -> u32 {
        self.pid_report("descendant")
    }

    /// The working directory the program started in.
    fn cwd(&self) -> String {
        self.report("cwd")
    }

    /// Ends the program and waits for the launcher.
    fn end(mut self) {
        fs::write(self.reports.path().join("stop"), "").expect("the stop file");
        assert_eq!(self.launcher.wait().code(), Some(0));
    }
}

#[test]
fn a_host_session_that_reports_itself_is_linked() {
    let world = world();
    let session = world.start_reporting("api", FIRST);

    assert_eq!(session.report("status"), "0");
    for stream in ["stdout", "stderr"] {
        let written = fs::read(session.reports.path().join(stream)).expect("a stream");
        assert!(
            written.is_empty(),
            "the hook wrote to {stream}: {written:?}"
        );
    }
    world.assert_linked(
        FIRST,
        "api",
        session.program_pid(),
        Location::Host,
        &session.cwd(),
    );
    assert!(
        !world.registry_file(FIRST).exists(),
        "the link is not in the session registry"
    );
    session.end();
}

#[test]
fn a_cage_session_is_linked_from_the_pid_of_a_descendant_of_its_program() {
    let world = world();
    let session = world.start("api", Location::Cage);
    let program_pid = session.program_pid();
    let descendant_pid = session.descendant_pid();
    assert_ne!(descendant_pid, program_pid);

    world.register(FIRST, &descendant_pid.to_string());

    world.assert_linked(FIRST, "api", program_pid, Location::Cage, REPORTED_CWD);
    assert!(!world.registry_file(FIRST).exists());
    session.end();
}

#[test]
fn a_new_session_id_for_the_same_session_host_moves_the_link_and_releases_the_old_one() {
    let world = world();
    let session = world.start("api", Location::Host);
    let program_pid = session.program_pid();
    let host_pid = program_pid.to_string();
    world.register(FIRST, &host_pid);
    let mut lifeline = world.hold_lifeline(FIRST);

    world.register(SECOND, &host_pid);

    world.assert_linked(SECOND, "api", program_pid, Location::Host, REPORTED_CWD);
    world.assert_released(FIRST, &mut lifeline);
    let linked = world.board_text(SECOND);
    world.register(SECOND, &host_pid);
    assert_eq!(world.board_text(SECOND), linked);
    let reported = |session: &str| {
        json!({
            "event": "registration",
            "session": session,
            "pid": program_pid,
            "name": "api",
            "location": "host",
            "program_pid": program_pid,
            "outcome": "linked",
        })
    };
    let mut moved = reported(SECOND);
    moved["released"] = json!([{"session": FIRST, "board": "deleted"}]);
    assert_eq!(
        world.registrations(),
        [reported(FIRST), moved, reported(SECOND)]
    );
    session.end();
}

#[test]
fn a_report_enters_the_event_log_with_its_fields_in_order() {
    let world = world();
    let session = world.start("api", Location::Cage);
    let program_pid = session.program_pid();

    world.register(FIRST, &session.descendant_pid().to_string());

    let [entry] = world.registrations().try_into().expect("one entry");
    let fields: Vec<_> = entry.as_object().expect("an object").keys().collect();
    assert_eq!(
        fields,
        [
            "event",
            "session",
            "pid",
            "name",
            "location",
            "program_pid",
            "outcome"
        ]
    );
    assert_eq!(entry["session"], FIRST);
    assert_eq!(entry["pid"], session.descendant_pid());
    assert_eq!(entry["location"], "cage");
    assert_eq!(entry["program_pid"], program_pid);
    session.end();
}

fn assert_an_old_session_id_with_content_is_kept_as_ended(give_content: impl Fn(&common::Board)) {
    let world = world();
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    give_content(&world.linked.board);
    let mut lifeline = world.hold_lifeline(FIRST);
    world.assert_live(FIRST, &mut lifeline);
    let before = world.board_file(FIRST);

    world.register(SECOND, &host_pid);

    let entries = world.registrations();
    assert_eq!(
        entries.last().expect("an entry")["released"],
        json!([{"session": FIRST, "board": "kept"}])
    );
    world.assert_only_link_and_seq_changed(FIRST, &before);
    world.assert_not_linked(FIRST);
    world.assert_lifeline_ended(FIRST, &mut lifeline);
    let view = world.linked.board.show(FIRST);
    assert_eq!(view["live"], false, "{view}");
    assert_eq!(view["controllable"], false, "{view}");
    let poll = world.linked.board.api("GET", "board", None);
    let entry = poll["sessions"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|entry| entry["id"] == FIRST)
        .unwrap_or_else(|| panic!("{FIRST} is not on the page: {poll}"));
    assert_eq!(entry["live"], false, "{entry}");
    session.end();
}

#[test]
fn an_old_session_id_with_a_title_is_kept_as_ended() {
    assert_an_old_session_id_with_content_is_kept_as_ended(|board| {
        board.session(FIRST, &json!({"title": "Work"}));
    });
}

#[test]
fn an_old_session_id_with_an_item_is_kept_as_ended() {
    assert_an_old_session_id_with_content_is_kept_as_ended(|board| {
        board.item(
            FIRST,
            "todo",
            &json!({"kind": "action", "status": "open", "title": "T"}),
        );
    });
}

#[test]
fn a_link_move_releases_only_the_session_id_that_loses_the_link() {
    let world = world();
    let api = world.start("api", Location::Host);
    let web = world.start("web", Location::Host);
    let api_pid = api.program_pid();
    world.register(FIRST, &api_pid.to_string());
    let mut first = world.hold_lifeline(FIRST);
    world.register(THIRD, &web.program_pid().to_string());
    let mut third = world.hold_lifeline(THIRD);
    world
        .linked
        .board
        .session(FOURTH, &json!({"title": "elsewhere"}));
    let mut fourth = world.hold_lifeline(FOURTH);
    world
        .linked
        .board
        .session(SECOND, &json!({"title": "next"}));
    let mut second = world.hold_lifeline(SECOND);
    let third_before = world.board_text(THIRD);
    let fourth_before = world.board_text(FOURTH);
    let second_before = world.board_file(SECOND);

    world.register(SECOND, &api_pid.to_string());

    assert_eq!(world.board_text(THIRD), third_before);
    assert_eq!(world.board_text(FOURTH), fourth_before);
    world.assert_live(THIRD, &mut third);
    world.assert_live(FOURTH, &mut fourth);
    let mut expected = second_before;
    expected["link"] = json!({
        "name": "api",
        "programPid": api_pid,
        "location": Location::Host.text(),
        "cwd": REPORTED_CWD,
        "takesDeliveries": true,
    });
    expected["seq"] = world.board_file(SECOND)["seq"].clone();
    assert_eq!(world.board_file(SECOND), expected);
    world.assert_live(SECOND, &mut second);
    world.assert_released(FIRST, &mut first);
    api.end();
    web.end();
}

#[test]
fn a_nested_run_on_the_host_changes_nothing() {
    let world = world();
    let session = world.start("api", Location::Host);
    let program_pid = session.program_pid();
    let descendant_pid = session.descendant_pid();
    world.register(FIRST, &program_pid.to_string());
    let mut first = world.hold_lifeline(FIRST);
    let first_before = world.board_text(FIRST);
    let ids_before = world.poll_ids();

    let reply = world.linked.board.api(
        "POST",
        &format!("sessions/{SECOND}/registration"),
        Some(&json!({"hostPid": descendant_pid, "cwd": REPORTED_CWD})),
    );
    assert_eq!(reply, json!({"controllable": false}));
    world.register(SECOND, &descendant_pid.to_string());

    let nested = json!({
        "event": "registration",
        "session": SECOND,
        "pid": descendant_pid,
        "name": "api",
        "location": "host",
        "program_pid": program_pid,
        "outcome": "nested_run",
    });
    let registrations = world.registrations();
    assert_eq!(registrations.len(), 3, "{registrations:?}");
    assert_eq!(registrations[1..], [nested.clone(), nested]);

    assert_eq!(world.board_text(FIRST), first_before);
    world.assert_linked(FIRST, "api", program_pid, Location::Host, REPORTED_CWD);
    world.assert_live(FIRST, &mut first);
    assert!(
        !world.linked.board.board_file(SECOND).exists(),
        "the board of {SECOND} is there"
    );
    world.assert_not_in_poll(SECOND);
    assert_eq!(world.poll_ids(), ids_before);
    session.end();
}

fn assert_a_nested_run_on_the_host_leaves_its_own_board_as_it_is(
    prepare_second: impl Fn(&World, &Launched),
) {
    let world = world();
    let api = world.start("api", Location::Host);
    let web = world.start("web", Location::Host);
    let api_pid = api.program_pid();
    world.register(FIRST, &api_pid.to_string());
    prepare_second(&world, &web);
    let first_before = world.board_text(FIRST);
    let second_before = world.board_text(SECOND);

    world.register(SECOND, &api.descendant_pid().to_string());

    assert_eq!(world.board_text(FIRST), first_before);
    assert_eq!(world.board_text(SECOND), second_before);
    world.assert_linked(FIRST, "api", api_pid, Location::Host, REPORTED_CWD);
    api.end();
    web.end();
}

#[test]
fn a_nested_run_on_the_host_leaves_its_own_board_as_it_is() {
    assert_a_nested_run_on_the_host_leaves_its_own_board_as_it_is(|world, _| {
        world
            .linked
            .board
            .session(SECOND, &json!({"title": "nested"}));
        world.assert_not_linked(SECOND);
    });
}

#[test]
fn a_nested_run_on_the_host_leaves_the_link_of_its_own_board_as_it_is() {
    assert_a_nested_run_on_the_host_leaves_its_own_board_as_it_is(|world, web| {
        let web_pid = web.program_pid();
        world.register(SECOND, &web_pid.to_string());
        world.assert_linked(SECOND, "web", web_pid, Location::Host, REPORTED_CWD);
    });
}

#[test]
fn in_a_cage_a_report_from_under_the_program_releases_the_old_session_id() {
    let world = world();
    let session = world.start("api", Location::Cage);
    let program_pid = session.program_pid();
    let host_pid = session.descendant_pid().to_string();
    world.register(FIRST, &host_pid);
    let mut lifeline = world.hold_lifeline(FIRST);

    world.register(SECOND, &host_pid);

    world.assert_linked(SECOND, "api", program_pid, Location::Cage, REPORTED_CWD);
    world.assert_released(FIRST, &mut lifeline);
    session.end();
}

#[test]
fn a_release_that_fails_is_logged_and_the_link_still_moves() {
    let world = world();
    let session = world.start("api", Location::Host);
    let program_pid = session.program_pid();
    let host_pid = program_pid.to_string();
    world.register(FIRST, &host_pid);
    world.linked.board.session(FIRST, &json!({"title": "Work"}));
    let stuck = world.lifeline_file(FIRST);
    fs::create_dir_all(&stuck).expect("a directory in place of the lifeline file");
    fs::write(stuck.join("keep"), "").expect("a file that keeps the directory");

    world.register(SECOND, &host_pid);

    world.assert_linked(SECOND, "api", program_pid, Location::Host, REPORTED_CWD);
    assert!(
        world.board_file(FIRST).get("link").is_none(),
        "{FIRST} holds a link"
    );
    wait_until(
        || {
            world
                .linked
                .board
                .server_log()
                .contains(&format!("cannot release session {FIRST}"))
        },
        PATIENCE,
        "the server to log the failed release",
    );
    session.end();
}

#[test]
fn a_report_from_outside_every_session_host_changes_nothing_visible() {
    let world = world();
    let session = world.start("api", Location::Host);
    world.register(FIRST, &session.program_pid().to_string());
    world
        .linked
        .board
        .session(SECOND, &json!({"title": "elsewhere"}));
    let before = [
        world.linked.board.show(FIRST),
        world.linked.board.show(SECOND),
    ];

    world.register(THIRD, &std::process::id().to_string());

    assert_eq!(
        world.registrations().last().expect("an entry"),
        &json!({
            "event": "registration",
            "session": THIRD,
            "pid": std::process::id(),
            "outcome": "no_session_host",
            "link_removed": false,
        })
    );
    assert!(!world.linked.board.board_file(THIRD).exists());
    assert!(!world.registry_file(THIRD).exists());
    assert_eq!(
        [
            world.linked.board.show(FIRST),
            world.linked.board.show(SECOND)
        ],
        before
    );
    session.end();
}

#[test]
fn a_claude_in_a_shell_is_linked_to_nothing_like_one_outside_every_session_host() {
    let world = world();
    let shell = world.start_shell("shell");
    let claude = shell.descendant_pid();

    world.register(FIRST, &claude.to_string());

    assert_eq!(
        world.registrations().last().expect("an entry"),
        &json!({
            "event": "registration",
            "session": FIRST,
            "pid": claude,
            "outcome": "no_session_host",
            "link_removed": false,
        })
    );
    assert!(!world.linked.board.board_file(FIRST).exists());
    assert!(!world.registry_file(FIRST).exists());
    shell.end();
}

#[test]
fn a_session_is_linked_whether_its_session_host_tells_no_kind_or_an_unknown_one() {
    for kind in [None, Some("later")] {
        let world = world();
        let session = world.start("api", Location::Host);
        let sandbox = &world.linked.sandbox;
        let mut info = session_info_on_the_wire(sandbox, "api");
        let fields = info.as_object_mut().expect("the information is an object");
        fields.remove("kind").expect("the information has a kind");
        if let Some(kind) = kind {
            fields.insert("kind".to_owned(), json!(kind));
        }
        let _host = FakeSessionHost::telling_in_place_of(sandbox, "api", info);

        world.register(FIRST, &session.program_pid().to_string());

        assert_eq!(world.board_file(FIRST)["link"]["name"], "api", "{kind:?}");
        let view = world.linked.board.show(FIRST);
        assert_eq!(view["controllable"], true, "{kind:?}: {view}");
        session.end();
    }
}

#[test]
fn a_session_that_stops_running_under_its_session_host_is_unlinked() {
    let world = world();
    let session = world.start("api", Location::Host);
    world.register(FIRST, &session.program_pid().to_string());
    world.assert_linked(
        FIRST,
        "api",
        session.program_pid(),
        Location::Host,
        REPORTED_CWD,
    );
    let mut lifeline = world.hold_lifeline(FIRST);

    world.register(FIRST, &std::process::id().to_string());

    world.assert_not_linked(FIRST);
    world.assert_live(FIRST, &mut lifeline);
    assert_eq!(
        world.registrations().last().expect("an entry"),
        &json!({
            "event": "registration",
            "session": FIRST,
            "pid": std::process::id(),
            "outcome": "no_session_host",
            "link_removed": true,
        })
    );
    session.end();
}

#[test]
fn no_entry_holds_the_working_directory() {
    let world = world();
    let api = world.start("api", Location::Host);
    let web = world.start("web", Location::Host);
    let api_pid = api.program_pid().to_string();
    world.register(FIRST, &api_pid);
    world.register(SECOND, &api_pid);
    world.register(THIRD, &api.descendant_pid().to_string());
    world.register(FOURTH, &web.program_pid().to_string());
    world.register(FOURTH, &std::process::id().to_string());

    let entries = world.linked.board.events(Some("registration"));
    assert_eq!(entries.len(), 5);
    for entry in entries {
        let text = entry.to_string();
        assert!(entry.get("cwd").is_none(), "{text}");
        assert!(!text.contains(REPORTED_CWD), "{text}");
        assert!(!text.contains("cwd"), "{text}");
    }
    api.end();
    web.end();
}

#[test]
fn an_unwritable_event_log_does_not_change_what_a_report_does() {
    let world = world();
    fs::create_dir(world.linked.board.state_file("events.jsonl")).expect("a directory for the log");
    let session = world.start("api", Location::Host);
    let program_pid = session.program_pid();
    let host_pid = program_pid.to_string();

    let reply = world.linked.board.api(
        "POST",
        &format!("sessions/{FIRST}/registration"),
        Some(&json!({"hostPid": program_pid, "cwd": REPORTED_CWD})),
    );
    assert_eq!(reply, json!({"controllable": true}));
    world.assert_linked(FIRST, "api", program_pid, Location::Host, REPORTED_CWD);
    let mut lifeline = world.hold_lifeline(FIRST);
    world.register(SECOND, &host_pid);

    world.assert_linked(SECOND, "api", program_pid, Location::Host, REPORTED_CWD);
    world.assert_released(FIRST, &mut lifeline);
    assert!(world.linked.board.server_log().contains("cannot write"));
    session.end();
}

#[test]
fn a_linked_session_with_no_items_is_live_until_its_program_ends() {
    let world = world();
    let session = world.start_reporting("api", FIRST);

    wait_until(
        || world.linked.board.show(FIRST)["live"] == true,
        PATIENCE,
        "the linked session to be live",
    );
    let view = world.linked.board.show(FIRST);
    assert_eq!(view["controllable"], true, "{view}");
    assert_eq!(view["items"], json!([]), "{view}");
    session.end();

    wait_until(
        || world.linked.board.show(FIRST)["live"] == false,
        PATIENCE,
        "the session to stop being live",
    );
    assert_eq!(world.linked.board.show(FIRST)["controllable"], true);
}

#[test]
fn links_survive_a_server_restart_and_new_ones_are_made_after_it() {
    let world = world();
    let first = world.start("api", Location::Host);
    let first_pid = first.program_pid();
    world.register(FIRST, &first_pid.to_string());
    world.linked.board.stop_serving();
    let second = world.start("web", Location::Cage);
    let second_pid = second.program_pid();

    world.linked.board.start_serving();

    world.assert_linked(FIRST, "api", first_pid, Location::Host, REPORTED_CWD);
    world.register(SECOND, &second_pid.to_string());
    world.assert_linked(SECOND, "web", second_pid, Location::Cage, REPORTED_CWD);
    world.register(THIRD, &first_pid.to_string());
    assert!(
        !world.linked.board.board_file(FIRST).exists(),
        "the board of {FIRST} is still there"
    );
    world.assert_linked(THIRD, "api", first_pid, Location::Host, REPORTED_CWD);
    world.assert_linked(SECOND, "web", second_pid, Location::Cage, REPORTED_CWD);
    first.end();
    second.end();
}

/// A session in the state Claude Code leaves it in between `SessionEnd` and the `SessionStart`
/// of the session id that replaces it: not live, but still linked.
fn assert_ended_but_still_linked_and_not_moved(
    world: &World,
    sid: &str,
    lifeline: &mut HeldLifeline,
) {
    world.assert_lifeline_ended(sid, lifeline);
    let entry = world
        .poll_entry(sid)
        .unwrap_or_else(|| panic!("{sid} is not on the page"));
    assert_eq!(entry["live"], false, "{entry}");
    assert_eq!(entry["controllable"], true, "{entry}");
    assert_eq!(world.moved(), json!({}));
}

#[test]
fn a_bare_old_session_id_is_reported_as_moved_to_the_new_one() {
    let world = world();
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    let mut lifeline = world.hold_lifeline(FIRST);

    world.ended(FIRST, &host_pid);
    assert_ended_but_still_linked_and_not_moved(&world, FIRST, &mut lifeline);
    world.register(SECOND, &host_pid);

    assert_eq!(world.moved(), json!({FIRST: SECOND}));
    world.assert_not_in_poll(FIRST);
    assert!(world.poll_entry(SECOND).is_some());
    session.end();
}

#[test]
fn a_kept_old_session_id_is_reported_as_moved_to_the_new_one() {
    let world = world();
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    world.linked.board.item(
        FIRST,
        "todo",
        &json!({"kind": "action", "status": "open", "title": "T"}),
    );
    let mut lifeline = world.hold_lifeline(FIRST);

    world.ended(FIRST, &host_pid);
    assert_ended_but_still_linked_and_not_moved(&world, FIRST, &mut lifeline);
    world.register(SECOND, &host_pid);

    assert_eq!(world.moved(), json!({FIRST: SECOND}));
    let entry = world
        .poll_entry(FIRST)
        .unwrap_or_else(|| panic!("{FIRST} is not on the page"));
    assert_eq!(entry["live"], false, "{entry}");
    assert_eq!(entry["controllable"], false, "{entry}");
    session.end();
}

#[test]
fn a_chain_of_moves_and_a_return_to_the_first_session_id_are_reported_exactly() {
    let world = world();
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    world.linked.board.item(
        FIRST,
        "todo",
        &json!({"kind": "action", "status": "open", "title": "T"}),
    );

    world.register(SECOND, &host_pid);
    world.register(THIRD, &host_pid);
    assert_eq!(world.moved(), json!({FIRST: SECOND, SECOND: THIRD}));

    world.register(FIRST, &host_pid);
    assert_eq!(world.moved(), json!({SECOND: THIRD, THIRD: FIRST}));
    session.end();
}

#[test]
fn a_report_from_another_session_host_or_a_nested_run_adds_no_move() {
    let world = world();
    let api = world.start("api", Location::Host);
    let web = world.start("web", Location::Host);
    let api_pid = api.program_pid();
    let web_pid = web.program_pid();
    world.register(FIRST, &api_pid.to_string());
    world.register(SECOND, &api_pid.to_string());
    let moved = json!({FIRST: SECOND});
    assert_eq!(world.moved(), moved);

    world.register(THIRD, &web_pid.to_string());
    assert_eq!(world.moved(), moved);
    world.register(FOURTH, &api.descendant_pid().to_string());
    assert_eq!(world.moved(), moved);
    api.end();
    web.end();
}

#[test]
fn nothing_is_reported_as_moved_while_no_link_has_moved() {
    let world = world();
    let api = world.start("api", Location::Host);
    let web = world.start("web", Location::Host);
    assert_eq!(world.moved(), json!({}));

    world.register(FIRST, &api.program_pid().to_string());
    world.register(SECOND, &web.program_pid().to_string());
    world.register(FIRST, &api.program_pid().to_string());

    assert_eq!(world.moved(), json!({}));
    api.end();
    web.end();
}

/// Makes an initiative with one phase in `place`, called `slug`, and returns its directory.
fn initiative(place: &TempDir, slug: &str) -> PathBuf {
    let directory = place.path().join(slug);
    fs::create_dir(&directory).expect("the initiative's directory");
    let phases = json!({"initiative": slug, "phases": [{"id": 1, "title": "One", "dir": "one"}]});
    fs::write(directory.join("PHASES.json"), phases.to_string()).expect("the phases");
    directory
}

impl World {
    /// Names the initiative directory of the session, or takes it back.
    fn name_initiative(&self, sid: &str, directory: Option<&PathBuf>) {
        self.linked.board.api(
            "POST",
            &format!("sessions/{sid}/initiative"),
            Some(&json!({"directory": directory})),
        );
    }

    /// The slug of the initiative the poll shows for the session, whose plan must be the same.
    fn initiative_of(&self, sid: &str) -> Option<String> {
        let entry = self.poll_entry(sid).expect("the session in the poll");
        assert_eq!(entry.get("initiativeDir"), None);
        let slug = entry
            .get("initiative")
            .map(|summary| summary["slug"].as_str().expect("a slug").to_owned());
        let path = format!("/api/sessions/{sid}/initiative");
        let (status, plan) = self.linked.board.http("GET", &path, None).expect("a reply");
        match &slug {
            Some(slug) => assert_eq!(plan["slug"], slug.as_str()),
            None => assert_eq!(status, 404, "{plan}"),
        }
        slug
    }
}

#[test]
fn a_session_goes_on_with_its_initiative_under_each_new_id() {
    let world = world();
    let place = tempfile::tempdir().expect("a directory for initiatives");
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    let directory = initiative(&place, "walk");
    let named = world
        .linked
        .board
        .sb(&["initiative", "--session", FIRST, path_arg(&directory)]);
    assert_eq!(named, Output::of(0, ""));

    world.register(SECOND, &host_pid);
    world.register(THIRD, &host_pid);

    for sid in [FIRST, SECOND, THIRD] {
        assert_eq!(world.initiative_of(sid).as_deref(), Some("walk"), "{sid}");
    }
    let poll = world.linked.board.api("GET", "board", None).to_string();
    let place = place.path().to_str().expect("a UTF-8 path");
    assert!(!poll.contains(place), "{poll}");
    session.end();
}

#[test]
fn a_session_resumed_in_the_same_program_goes_on_with_the_initiative_of_that_program() {
    let world = world();
    let place = tempfile::tempdir().expect("a directory for initiatives");
    world
        .linked
        .board
        .session(SECOND, &json!({"title": "earlier"}));
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    world.name_initiative(FIRST, Some(&initiative(&place, "walk")));

    world.register(SECOND, &host_pid);

    assert_eq!(world.initiative_of(SECOND).as_deref(), Some("walk"));
    let file = fs::read_to_string(world.linked.board.board_file(SECOND)).expect("the board file");
    let stored: Value = serde_json::from_str(&file).expect("a JSON board");
    assert_eq!(stored["session"]["title"], "earlier");
    session.end();
}

#[test]
fn a_session_keeps_the_initiative_it_names_itself_when_the_link_moves_to_it() {
    let world = world();
    let place = tempfile::tempdir().expect("a directory for initiatives");
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    world.name_initiative(FIRST, Some(&initiative(&place, "walk")));
    world.linked.board.session(SECOND, &json!({"title": "own"}));
    world.name_initiative(SECOND, Some(&initiative(&place, "before")));

    world.register(SECOND, &host_pid);
    assert_eq!(world.initiative_of(SECOND).as_deref(), Some("before"));

    world.register(THIRD, &host_pid);
    world.name_initiative(THIRD, Some(&initiative(&place, "after")));
    world.register(THIRD, &host_pid);
    assert_eq!(world.initiative_of(THIRD).as_deref(), Some("after"));

    // Back under an id that has one of its own.
    world.register(FIRST, &host_pid);
    assert_eq!(world.initiative_of(FIRST).as_deref(), Some("walk"));
    session.end();
}

#[test]
fn an_initiative_that_was_taken_back_on_either_side_is_not_carried_to_the_new_id() {
    let world = world();
    let place = tempfile::tempdir().expect("a directory for initiatives");
    let directory = initiative(&place, "walk");
    let session = world.start("api", Location::Host);
    let host_pid = session.program_pid().to_string();
    world.register(FIRST, &host_pid);
    world
        .linked
        .board
        .session(FIRST, &json!({"title": "first"}));
    world.register(SECOND, &host_pid);
    assert_eq!(world.initiative_of(SECOND), None);

    world.name_initiative(SECOND, Some(&directory));
    world
        .linked
        .board
        .session(THIRD, &json!({"title": "third"}));
    world.name_initiative(THIRD, None);
    world.register(THIRD, &host_pid);
    assert_eq!(world.initiative_of(SECOND).as_deref(), Some("walk"));
    assert_eq!(world.initiative_of(THIRD), None);

    world.name_initiative(THIRD, Some(&directory));
    world.name_initiative(THIRD, None);
    world.register(FOURTH, &host_pid);
    world
        .linked
        .board
        .session(FOURTH, &json!({"title": "fourth"}));
    assert_eq!(world.initiative_of(FOURTH), None);
    session.end();
}

#[test]
fn a_session_in_a_newly_launched_program_is_given_no_initiative() {
    let world = world();
    let place = tempfile::tempdir().expect("a directory for initiatives");
    let ended = world.start("api", Location::Host);
    world.register(FIRST, &ended.program_pid().to_string());
    world.name_initiative(FIRST, Some(&initiative(&place, "walk")));
    ended.end();

    let launched = world.start("api", Location::Host);
    world.register(SECOND, &launched.program_pid().to_string());

    assert_eq!(world.initiative_of(SECOND), None);
    assert_eq!(world.initiative_of(FIRST).as_deref(), Some("walk"));
    launched.end();
}
