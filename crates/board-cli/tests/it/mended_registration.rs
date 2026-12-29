//! A session whose registration report got no answer is registered all the same, end to end: a real
//! board server, real session hosts and real hooks, with a relay between the hooks and the server
//! that keeps the answers of the first reports from them.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use crate::common::Relay;
use crate::pty::{
    ASKED_SESSION_ID, PATIENCE, Running, Starting, Terminal, hook_sample, wait_until,
};

/// Far longer than a start takes whose hook gives up on its first report, and than the ten seconds
/// in which the server asks a session for one report at most.
const MENDING: Duration = Duration::from_secs(40);
const NAME: &str = "harbor";

/// A board on the stand-in desktop, and the directory its session runs in.
struct World {
    starting: Starting,
    directory: PathBuf,
}

impl World {
    fn new() -> Self {
        let starting = Starting::new(&[]);
        let directory = starting.directory_outside_work_roots("harbor-app");
        Self {
            starting,
            directory,
        }
    }

    /// Launches the session at the desk with a stand-in that reports it on `port`.
    fn launch(&self, port: u16) -> (Terminal, Running) {
        self.starting.register(ASKED_SESSION_ID);
        self.starting
            .launch_at_desk_reporting_to(port, NAME, &self.directory)
    }

    /// Resumes the session, whose program finds the server through `relay`.
    fn resume_through(&self, relay: &Relay) -> String {
        self.starting.register_resumed(None);
        self.starting
            .desktop
            .set_variable("AGENT_BOARD_PORT", &relay.port.to_string());
        self.starting.resume(&json!({}))
    }

    fn session(&self) -> Value {
        self.starting.board.page_session(ASKED_SESSION_ID)
    }

    fn wait_until_live(&self) {
        wait_until(
            || self.is_live(),
            MENDING,
            "the session to be on the board and live",
        );
    }

    fn is_live(&self) -> bool {
        let board = self.starting.board.api("GET", "board", None);
        board["sessions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|session| session["id"] == ASKED_SESSION_ID && session["live"] == true)
    }

    /// Has the program send the recorded hook input `sample` with the command of its start, and
    /// returns once the server has taken the event.
    fn send(&self, sample: &str) {
        let mut input = hook_sample(sample);
        input["session_id"] = json!(ASKED_SESSION_ID);
        input["cwd"] = json!(self.directory);
        let event = input["hook_event_name"].clone();
        let event = event.as_str().expect("an event name");
        let before = self.taken(event);
        self.starting.send_event(&input);
        wait_until(
            || self.taken(event) > before,
            PATIENCE,
            &format!("the {event} to be taken"),
        );
    }

    /// How many events called `event` the server has taken.
    fn taken(&self, event: &str) -> usize {
        self.starting
            .board
            .events(Some("session_event"))
            .iter()
            .filter(|entry| entry["hook_event"] == event)
            .count()
    }

    /// Why the server asked for a report, each time it did.
    fn reasons(&self) -> Vec<Value> {
        self.starting
            .board
            .events(Some("report_wanted"))
            .iter()
            .map(|entry| {
                assert_eq!(entry["session"], ASKED_SESSION_ID);
                entry["reason"].clone()
            })
            .collect()
    }

    /// For each registration report the server took, whether it was a repeated one. All of them
    /// linked the session.
    fn repeated(&self) -> Vec<bool> {
        self.starting
            .board
            .events(Some("registration"))
            .iter()
            .map(|entry| {
                assert_eq!(entry["session"], ASKED_SESSION_ID);
                assert_eq!(entry["outcome"], "linked", "{entry}");
                entry["again"] == true
            })
            .collect()
    }

    fn why_not_resumable(&self) -> Value {
        let controls = self.starting.board.api("GET", "session-controls", None);
        controls["sessions"][ASKED_SESSION_ID]["whyNotResumable"].clone()
    }

    /// The name of the session host the session is linked to.
    fn linked_name(&self) -> Value {
        let file = self.starting.board.board_file(ASKED_SESSION_ID);
        let board = std::fs::read(file).expect("the board file");
        let board: Value = serde_json::from_slice(&board).expect("JSON");
        board["link"]["name"].clone()
    }
}

#[test]
fn a_report_taken_late_is_mended_by_the_start_itself() {
    let world = World::new();
    let relay = Relay::taking_late(world.starting.board.port, 1);

    let _session = world.launch(relay.port);

    world.wait_until_live();
    world.send("Stop--plain");
    assert_eq!(world.reasons(), ["no_lifeline"]);
    assert_eq!(world.repeated(), [false, true]);
    assert_eq!((relay.held(), relay.reports_passed_on()), (1, 2));
}

#[test]
fn a_session_whose_start_is_not_mended_is_mended_by_a_later_event() {
    let world = World::new();
    let relay = Relay::taking_late(world.starting.board.port, 2);

    let _session = world.launch(relay.port);

    // From here on nothing but a further event can make the session live.
    wait_until(
        || relay.held() == 2,
        MENDING,
        "both reports of the start to be held",
    );
    assert_eq!(world.session()["live"], false);
    assert_eq!(world.linked_name(), NAME);
    assert_eq!(world.why_not_resumable(), "running");
    assert_eq!(world.reasons(), ["no_lifeline"]);

    wait_until(
        || {
            world.send("Stop--plain");
            world.reasons().len() == 2
        },
        MENDING,
        "an event to be asked for a report",
    );
    world.wait_until_live();
    world.send("Stop--plain");
    assert_eq!(world.reasons(), ["no_lifeline", "no_lifeline"]);
    assert_eq!(world.repeated(), [false, true, true]);
    assert_eq!(relay.held(), 2);
}

#[test]
fn an_ended_session_whose_new_report_never_arrives_is_linked_to_its_new_session_host() {
    let world = World::new();
    let (_terminal, mut launcher) = world.launch(world.starting.board.port);
    world.wait_until_live();
    world.send("SessionEnd--exit");
    world.starting.end_program();
    assert_eq!(launcher.wait().code(), Some(0));
    assert!(
        world
            .starting
            .board
            .end_lifelines(ASKED_SESSION_ID, PATIENCE),
        "the session still has a lifeline"
    );
    world.starting.write_conversation();
    assert_eq!(world.linked_name(), NAME);
    let relay = Relay::never_taking(world.starting.board.port, 1);

    let name = world.resume_through(&relay);

    world.wait_until_live();
    world.send("Stop--plain");
    assert_ne!(name, NAME);
    assert_eq!(world.linked_name(), name);
    assert_eq!(world.reasons(), ["other_session_host"]);
    assert_eq!(world.repeated(), [false, true]);
    assert_eq!((relay.held(), relay.reports_passed_on()), (1, 1));
    // The first of the two is the launch at the desk: the start that was dropped was sent again.
    assert_eq!(world.taken("SessionStart"), 2);
}

#[test]
fn a_paused_session_whose_report_is_taken_late_is_told_once_to_carry_on() {
    let world = World::new();
    world.starting.write_paused("host", &world.directory);
    let relay = Relay::taking_late(world.starting.board.port, 1);

    world.resume_through(&relay);
    assert_eq!(world.session()["resuming"]["words"], "Resuming…");

    world.wait_until_live();
    wait_until(
        || world.starting.typed().contains("[[board:"),
        PATIENCE,
        "the resume message",
    );
    let session = world.session();
    assert_eq!(session.get("resuming"), None);
    assert_eq!(session.get("resumeFailed"), None);
    world.send("Stop--plain");
    let typed = world.starting.typed();
    assert_eq!(typed.matches("Board: ").count(), 1, "{typed}");
    assert!(typed.contains("Board: resume"), "{typed}");
    assert_eq!(world.reasons(), ["no_lifeline"]);
    assert_eq!(world.repeated(), [false, true]);
    assert_eq!(relay.held(), 1);
}

#[test]
fn a_start_whose_report_is_answered_sends_no_other() {
    let world = World::new();
    let relay = Relay::passing(world.starting.board.port);

    let _session = world.launch(relay.port);

    world.wait_until_live();
    world.send("Stop--plain");
    assert_eq!(world.reasons(), [] as [Value; 0]);
    assert_eq!(world.repeated(), [false]);
    assert_eq!((relay.held(), relay.reports_passed_on()), (0, 1));
}
