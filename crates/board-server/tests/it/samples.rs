//! The samples of what the server sends, on which the page's types are checked.
//!
//! Each test makes one answer in process and compares it with its file in
//! `web/tests/fixtures/payloads/`. What no test can give, such as a temporary directory or a time
//! the server takes from its clock, is replaced field by field.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod addresses;
mod board;
mod deploys;
mod initiative;
mod machine;
mod pausing;
mod push;
mod sessions;
mod start;
mod task_work;
mod terminal;
mod usage;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::common::{Harness, Reply};
use axum::http::StatusCode;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use serde_json::{Map, Value};
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

const DIRECTORY: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/tests/fixtures/payloads"
);
const WRITE: &str = "WRITE_PAYLOAD_SAMPLES";
const WRITE_COMMAND: &str = "WRITE_PAYLOAD_SAMPLES=1 cargo nextest run --locked --workspace \
     -E 'package(board-server) and test(samples)'";
/// Where the samples say that everything in a temporary directory is.
const HOME: &str = "/home/user";
/// How long an answer may take to hold what a background task puts there.
const SHOWN_WITHIN: Duration = Duration::from_secs(20);

/// Compares `sample` with the file `name`, in which it has to fit `payload`, a type of
/// `payloads.ts` or a list of one.
fn check(name: &str, payload: &str, sample: &Value) {
    let path = Path::new(DIRECTORY).join(name);
    let text = file_text(payload, sample);
    if std::env::var(WRITE).is_ok_and(|value| value == "1") {
        fs::create_dir_all(DIRECTORY).expect("the samples directory");
        fs::write(&path, text).expect("a sample file");
        return;
    }
    let held = match fs::read_to_string(&path) {
        Ok(held) => held,
        Err(error) => panic!("the sample {name} cannot be read: {error}\n{}", advice()),
    };
    if held != text {
        let (line, held, made) = first_difference(&held, &text);
        panic!(
            "the sample {name} differs from what the server answers, first at line {line}:\n\
             file:   {held}\nserver: {made}\n{}",
            advice()
        );
    }
}

fn advice() -> String {
    format!("If the change is meant, write the samples again from the root:\n{WRITE_COMMAND}")
}

fn file_text(payload: &str, sample: &Value) -> String {
    let imported = payload.trim_end_matches("[]");
    let sample = serde_json::to_string_pretty(&sorted(sample)).expect("JSON");
    format!(
        "// Written by the samples test of board-server.\n\
         import type {{ {imported} }} from \"../../../src/payloads.ts\";\n\n\
         // prettier-ignore\n\
         export default {sample} satisfies {payload};\n"
    )
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by_key(|(name, _)| *name);
            let fields = fields
                .into_iter()
                .map(|(name, value)| (name.clone(), sorted(value)));
            Value::Object(fields.collect::<Map<_, _>>())
        }
        Value::Array(entries) => entries.iter().map(sorted).collect(),
        other => other.clone(),
    }
}

fn first_difference<'a>(held: &'a str, made: &'a str) -> (usize, &'a str, &'a str) {
    let (mut held, mut made) = (held.lines(), made.lines());
    let mut line = 1;
    loop {
        match (held.next(), made.next()) {
            (Some(held), Some(made)) if held == made => line += 1,
            (None, None) => return (line, "(only the line ends differ)", ""),
            (held, made) => {
                return (line, held.unwrap_or("(end)"), made.unwrap_or("(end)"));
            }
        }
    }
}

fn answered(reply: &Reply) -> Value {
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()
}

fn text_at<'a>(sample: &'a mut Value, pointer: &str) -> &'a mut String {
    match sample.pointer_mut(pointer) {
        Some(Value::String(text)) => text,
        other => panic!("{pointer} should be a text, not {other:?}"),
    }
}

/// Puts `fixed` in place of the text at `pointer`, which differs from run to run.
fn replace(sample: &mut Value, pointer: &str, fixed: &str) {
    fixed.clone_into(text_at(sample, pointer));
}

/// Moves the path at `pointer` from the temporary directory `from` to [`HOME`].
fn relocate(sample: &mut Value, pointer: &str, from: &Path) {
    let path = text_at(sample, pointer);
    let rest = Path::new(path.as_str())
        .strip_prefix(from)
        .unwrap_or_else(|_| panic!("{pointer} should be in {}: {path}", from.display()));
    let moved = if rest.as_os_str().is_empty() {
        PathBuf::from(HOME)
    } else {
        Path::new(HOME).join(rest)
    };
    moved.to_str().expect("UTF-8").clone_into(path);
}

/// Asks for `path` until `shown` holds for the answer.
async fn until(board: &Harness, path: &str, shown: impl Fn(&Value) -> bool) -> Value {
    let mut last = Value::Null;
    let waited = tokio::time::timeout(SHOWN_WITHIN, async {
        loop {
            last = answered(&board.get(path).await);
            if shown(&last) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "{path} never showed it: {last}");
    last
}

/// Marks the session `sid` as running for as long as the file is kept.
fn live(board: &Harness, sid: &str) -> File {
    let lifelines = board.path("lifelines");
    fs::create_dir_all(&lifelines).expect("lifelines directory");
    let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
    lifeline.try_lock().expect("nothing else locks it");
    lifeline
}

fn session_name(name: &str) -> SessionName {
    name.parse().expect("a session name")
}

fn session_info(name: &str, location: SessionLocation) -> SessionInfo {
    SessionInfo {
        name: name.to_owned(),
        kind: SessionKind::Claude,
        location,
        directory: "/work".to_owned(),
        program_pid: 4242,
        session_host_pids: Vec::new(),
        size: Size { cols: 80, rows: 24 },
        viewers: Vec::new(),
        size_owner: None,
        takes_deliveries: false,
        resumed_start: None,
    }
}

fn bind(sockets: &SocketDirectory, name: &str) -> UnixListener {
    sockets.ensure().expect("a control-socket directory");
    UnixListener::bind(sockets.socket_path(&session_name(name))).expect("a control socket")
}

/// Stands in for a session host that answers every connection with `info`.
fn serve_session_host(sockets: &SocketDirectory, info: SessionInfo) -> JoinHandle<()> {
    let listener = bind(sockets, &info.name);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            if protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                .await
                .is_ok()
            {
                let info = Message::SessionInfo(info.clone());
                let _ = protocol::write_message(&mut stream, &info).await;
            }
        }
    })
}
