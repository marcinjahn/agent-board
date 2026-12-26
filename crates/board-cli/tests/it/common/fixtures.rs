//! What a test puts in place or reads back around the server: the state directory, the event
//! log, the lifelines of running sessions and deploy hubs.

use std::fs::{self, File};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_core::board::Link;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use super::{Board, DEPLOY_OWNER, POLL};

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

    /// The lifeline processes of the session that this board's hooks started.
    pub fn lifeline_processes(&self, sid: &str) -> Vec<Pid> {
        let checkout = self.checkout().to_string_lossy();
        assert!(self.entry().starts_with(&*checkout));
        let arguments = format!("\0lifeline\0{sid}\0");
        fs::read_dir("/proc")
            .expect("the processes")
            .filter_map(|process| {
                let process = process.ok()?;
                let pid = process.file_name().to_str()?.parse().ok()?;
                let line = fs::read(process.path().join("cmdline")).ok()?;
                let line = String::from_utf8_lossy(&line);
                (line.contains(&*checkout) && line.contains(&arguments))
                    .then(|| Pid::from_raw(pid))?
            })
            .collect()
    }

    /// Ends the lifelines of a session whose program ends, which would otherwise notice that only
    /// at their next look; whether none is left at `timeout`.
    pub fn end_lifelines(&self, sid: &str, timeout: Duration) -> bool {
        wait_until(timeout, || {
            let running = self.lifeline_processes(sid);
            for &pid in &running {
                // One that has ended meanwhile is what is waited for.
                let _ = kill_process(pid, Signal::TERM);
            }
            running.is_empty()
        })
    }

    /// A deploy hub that takes requests: its Claude Code runs, and its board is linked to a session
    /// host that takes deliveries. That session host does not exist, so typing a request fails.
    pub fn make_hub(&self, sid: &str) {
        self.session(
            sid,
            &json!({"title": "deploy hub", "views": ["deployments"]}),
        );
        self.link(sid);
        self.make_live(sid);
    }

    /// Links the board of `sid` to a session host of the same name that takes deliveries.
    fn link(&self, sid: &str) {
        let store = self.store();
        let mut board = store.load(sid).expect("the board of the session");
        board.set_link(&Link {
            name: sid.to_owned(),
            program_pid: std::process::id(),
            location: "host".to_owned(),
            cwd: "/work".to_owned(),
            takes_deliveries: true,
        });
        store.save(sid, &board).expect("the board is written");
    }
}
