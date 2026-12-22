//! A session started through the board whose program asks a question before it reports itself,
//! and the addresses by name that reach it meanwhile.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::{ControlView, PATIENCE, QUESTION, Starting, path_arg, wait_until};
use crate::common::Board;

/// The session id the program of an [`Asking`] session reports itself under.
pub const ASKED_SESSION_ID: &str = "00000001-5c3e-4f71-a8d2-6e4b0c9f1a35";

/// A session started through the board, whose program has asked its question and not yet reported
/// itself.
pub struct Asking {
    pub starting: Starting,
    pub name: String,
    pub directory: String,
}

impl Asking {
    pub fn start() -> Self {
        Self::on(Starting::new(&[]))
    }

    /// Like [`Asking::start`], on the board and desktop of `starting`.
    pub fn on(starting: Starting) -> Self {
        starting.ask_before_registering(ASKED_SESSION_ID);
        let directory = starting.directory_outside_work_roots("harbor-app");
        let name = starting.start_cleanly(&host_request(&directory));
        Self {
            directory: path_arg(&directory).to_owned(),
            starting,
            name,
        }
    }

    pub fn board(&self) -> &Board {
        &self.starting.board
    }

    /// The terminal by name, once it shows the question.
    pub fn open_by_name(&self) -> ControlView {
        let mut view =
            ControlView::try_connect_path(self.board().port, &terminal_by_name(&self.name))
                .expect("the terminal of the starting session opens");
        view.wait_for_bytes(QUESTION.as_bytes());
        view
    }

    /// What `GET /api/start/<name>` answers.
    pub fn lookup(&self) -> Value {
        let (status, reply) = self
            .board()
            .http("GET", &format!("/api/start/{}", self.name), None)
            .expect("the board answers");
        assert_eq!(status, 200, "{reply}");
        reply
    }

    pub fn listed_as_starting(&self) -> Value {
        json!([{"name": self.name, "location": "host", "directory": self.directory}])
    }

    /// The keys the program got, in hex.
    pub fn keys(&self) -> String {
        fs::read_to_string(self.starting.keys_record()).expect("the record of the keys")
    }

    pub fn wait_until_live(&self) {
        wait_until(
            || {
                board_state(self.board())["sessions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|session| session["id"] == ASKED_SESSION_ID && session["live"] == true)
            },
            PATIENCE,
            "the session to register and be live",
        );
    }

    pub fn wait_until_the_session_host_is_gone(&self) {
        let socket = self.starting.desktop.sandbox.socket_path(&self.name);
        wait_until(|| !socket.exists(), PATIENCE, "the session host to be gone");
    }
}

/// The request to start a session on the host in `directory`.
pub fn host_request(directory: &Path) -> Value {
    json!({"directory": path_arg(directory), "location": "host"})
}

/// What `GET /api/board` answers.
pub fn board_state(board: &Board) -> Value {
    board.api("GET", "board", None)
}

pub fn terminal_by_name(name: &str) -> String {
    format!("/api/start/{name}/terminal")
}

pub fn ending_by_name(name: &str) -> String {
    format!("/api/start/{name}/ending")
}
