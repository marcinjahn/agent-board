//! What a test puts in place or reads back around the server: the state directory, the event
//! log, the lifelines of running sessions and deploy hubs.

use std::fs::{self, File};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Board, DEPLOY_OWNER, POLL, Watcher};

/// Waits until `condition` holds, polling it; what it says at the end.
pub fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while !condition() && Instant::now() < deadline {
        sleep(POLL);
    }
    condition()
}

pub fn pull_url(repo: &str, number: u32) -> String {
    format!("https://github.com/{DEPLOY_OWNER}/{repo}/pull/{number}")
}

impl Board {
    pub fn board_file(&self, sid: &str) -> PathBuf {
        self.state().join("boards").join(format!("{sid}.json"))
    }

    /// The events the server logged, of the one kind if a name is given.
    pub fn events(&self, name: Option<&str>) -> Vec<Value> {
        let Ok(log) = fs::read_to_string(self.state_file("events.jsonl")) else {
            return Vec::new();
        };
        log.lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON event"))
            .filter(|event| name.is_none_or(|name| event["event"] == name))
            .collect()
    }

    /// The events of a kind once there are `count` of them, or those there are at `timeout`.
    pub fn wait_for_events(&self, name: &str, count: usize, timeout: Duration) -> Vec<Value> {
        wait_until(timeout, || self.events(Some(name)).len() >= count);
        self.events(Some(name))
    }

    /// Marks the session's Claude Code as running for the rest of the test, as its lifeline does.
    pub fn make_live(&self, sid: &str) {
        let lifelines = self.state_file("lifelines");
        fs::create_dir_all(&lifelines).expect("the lifelines directory");
        let path = lifelines.join(sid);
        // A test may mark a session as running more than once; a new file takes the place of the
        // one it holds already.
        let _ = fs::remove_file(&path);
        let lifeline = File::create(path).expect("a lifeline");
        lifeline.lock().expect("the lifeline is held");
        self.lifelines.borrow_mut().push(lifeline);
    }

    /// A deploy hub session whose Claude Code runs, and which has no watcher yet.
    pub fn make_hub_session(&self, sid: &str) {
        self.session(
            sid,
            &json!({"title": "deploy hub", "acceptsDeployRequests": true}),
        );
        self.make_live(sid);
    }

    /// A deploy hub session that listens. Returns its watcher.
    pub fn make_hub(&self, sid: &str) -> Watcher {
        self.make_hub_session(sid);
        self.start_listening_watcher(sid)
    }

    /// A deploy hub session whose watcher has just reported, and which has not started its next.
    pub fn make_hub_between_watchers(&self, sid: &str) {
        self.make_hub_session(sid);
        let reported = format!("{sid}-reported");
        self.claim(sid, Some(&json!({"watcher": reported, "start": true})));
        self.end_watcher(sid, &reported, "requested");
    }

    /// A deploy hub session whose watcher asked for input just now and was answered at once, so
    /// that it listens with no request held open.
    pub fn make_hub_that_was_answered(&self, sid: &str) {
        self.make_hub_session(sid);
        let answered = format!("{sid}-answered");
        self.claim(sid, Some(&json!({"watcher": answered, "start": true})));
    }
}
