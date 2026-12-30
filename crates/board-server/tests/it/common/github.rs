//! A stand-in for `gh` and the GitHub behind it.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{self, BufRead, BufReader, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use board_server::GithubSettings;
use serde_json::Value;
use tempfile::TempDir;

const PATIENCE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);
/// Rounds after which something that must not happen would have happened.
pub const SEVERAL: usize = 4;
/// What only a failing `gh` prints, or a GitHub that refuses.
pub const LEAK: &str = "words only gh said";
/// The hourly limit of the REST interface, and when it starts anew.
pub const LIMIT: u64 = 5000;
pub const RESETS_AT: i64 = 1_765_800_000;

/// A `gh` whose answers a test can change at any time.
///
/// Of `gh pr view` and `gh api graphql` it keeps the address and the process of each call, and
/// knows a pull request by its number, and a commit by its hash without the leading zeros. Reads
/// of the REST interface are known by the address they ask for, and each is kept with all of its
/// arguments.
pub struct Gh {
    directory: TempDir,
    rest: Rest,
}

impl Gh {
    /// One that fails for every address.
    pub fn new() -> Self {
        let directory = tempfile::tempdir().expect("a directory for gh");
        fs::create_dir(directory.path().join("answers")).expect("a directory for the answers");
        let gh = Self {
            directory,
            rest: Rest::start(),
        };
        gh.write_program(
            "gh",
            &format!(
                r#"#!/bin/sh
cd '{}' || exit 1
case "$1 $2" in
  'pr view') about="${{3##*/}}" ;;
  'api graphql')
    for about in "$@"; do
      case "$about" in oid=*) break ;; esac
    done
    about="${{about#oid=}}"
    while [ "${{about#0}}" != "$about" ]; do about="${{about#0}}"; done
    ;;
  'api '*) exec ./rest "$@" ;;
  *) exit 1 ;;
esac
printf '%s %s\n' "$about" "$$" >>calls
[ -e "answers/$about" ] || exit 1
. "./answers/$about"
"#,
                gh.directory.path().display()
            ),
        );
        gh.write_program(
            "rest",
            &format!(
                r#"#!/bin/bash
exec 3<>/dev/tcp/{}/{} || exit 1
printf '%s\0' "$#" "$@" >&3
read -r code <&3 || exit 1
cat <&3
exit "$code"
"#,
                gh.rest.address.ip(),
                gh.rest.address.port()
            ),
        );
        gh
    }

    fn write_program(&self, name: &str, script: &str) {
        let program = self.directory.path().join(name);
        fs::write(&program, script).expect("the stand-in");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("an executable");
    }

    pub fn program(&self) -> PathBuf {
        self.directory.path().join("gh")
    }

    /// Settings that ask this `gh` and give it more time than any test takes.
    pub fn settings(&self) -> GithubSettings {
        GithubSettings {
            program: self.program().into(),
            timeout: Duration::from_mins(5),
        }
    }

    /// Makes calls about `number` run `script` from now on.
    fn runs(&self, number: u32, script: &str) {
        let part = self.directory.path().join("answer.part");
        fs::write(&part, script).expect("an answer");
        fs::rename(
            part,
            self.directory.path().join(format!("answers/{number}")),
        )
        .expect("the answer in place");
    }

    pub fn answers(&self, number: u32, answer: &Value) {
        self.runs(number, &format!("printf '%s' '{answer}'"));
    }

    /// As [`Gh::answers`], but only once [`Gh::release`] was called.
    pub fn holds(&self, number: u32, answer: &Value) {
        self.runs(
            number,
            &format!("while [ ! -e released ]; do sleep 0.01; done\nprintf '%s' '{answer}'"),
        );
    }

    /// Lets go of all that is held, reads of the REST interface included.
    pub fn release(&self) {
        fs::write(self.directory.path().join("released"), "").expect("the release");
        self.rest.shared.lock().held.clear();
        self.rest.shared.changed.notify_all();
    }

    pub fn fails(&self, number: u32) {
        self.runs(
            number,
            &format!("printf '{LEAK}' >&2\nprintf '{LEAK}'\nexit 1"),
        );
    }

    pub fn hangs(&self, number: u32) {
        self.runs(number, "exec sleep 600");
    }

    /// The number and the process of every call that was no read of the REST interface.
    pub fn calls(&self) -> Vec<(u32, u32)> {
        fs::read_to_string(self.directory.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let (number, process) = line.split_once(' ').expect("a call");
                (
                    number.parse().expect("a number"),
                    process.parse().expect("a process id"),
                )
            })
            .collect()
    }

    pub fn calls_about(&self, number: u32) -> usize {
        self.calls()
            .iter()
            .filter(|&&(about, _)| about == number)
            .count()
    }

    pub async fn until_called(&self, number: u32, times: usize) {
        until(|| self.calls_about(number) >= times, "gh to be called").await;
    }

    /// Waits until rounds that began after this call have ended.
    pub async fn rounds_pass(&self, number: u32) {
        self.until_called(number, self.calls_about(number) + SEVERAL)
            .await;
    }

    /// Answers reads of `address` with `body`, and with "unchanged" for one that has it already.
    /// An address that was never given an answer is not found.
    pub fn serves(&self, address: &str, body: &Value) {
        self.rest.answer(address, RestAnswer::Body(body.clone()));
    }

    /// As [`Gh::serves`], but only once [`Gh::release`] was called.
    pub fn holds_read(&self, address: &str, body: &Value) {
        self.rest.shared.lock().held.insert(address.to_owned());
        self.serves(address, body);
    }

    /// Answers reads of `address` with just this status line, these headers and this body.
    pub fn responds(&self, address: &str, status: &str, headers: &[(&str, &str)], body: &str) {
        let mut head = String::new();
        for (name, value) in headers {
            write!(head, "{name}: {value}\r\n").expect("a header");
        }
        let output = format!("HTTP/2.0 {status}\r\n{head}\r\n{body}");
        self.prints(address, exit_code(status), &output);
    }

    /// Makes reads of `address` print `output` and end with `exit`.
    pub fn prints(&self, address: &str, exit: u8, output: &str) {
        let output = output.to_owned();
        self.rest
            .answer(address, RestAnswer::Printed { exit, output });
    }

    /// Leaves `remaining` reads of the hourly limit. Reads beyond it are refused.
    pub fn leaves(&self, remaining: u64) {
        self.rest.shared.lock().remaining = remaining;
    }

    /// Has the hourly limit start anew at `second` instead of at [`RESETS_AT`].
    pub fn resets_at(&self, second: i64) {
        self.rest.shared.lock().resets_at = second;
    }

    /// The arguments of every read of the REST interface.
    pub fn reads(&self) -> Vec<Vec<String>> {
        self.rest.shared.lock().reads.clone()
    }
}

/// `gh` ends well for a success only.
fn exit_code(status: &str) -> u8 {
    u8::from(!status.starts_with('2'))
}

/// The REST interface of GitHub, which the stand-in reaches on a port of this machine.
struct Rest {
    address: SocketAddr,
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<RestState>,
    changed: Condvar,
}

struct RestState {
    answers: HashMap<String, RestAnswer>,
    held: HashSet<String>,
    reads: Vec<Vec<String>>,
    remaining: u64,
    resets_at: i64,
    has_ended: bool,
}

#[derive(Clone)]
enum RestAnswer {
    Body(Value),
    Printed { exit: u8, output: String },
}

impl Rest {
    fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let address = listener.local_addr().expect("its address");
        let shared = Arc::new(Shared {
            state: Mutex::new(RestState {
                answers: HashMap::new(),
                held: HashSet::new(),
                reads: Vec::new(),
                remaining: LIMIT,
                resets_at: RESETS_AT,
                has_ended: false,
            }),
            changed: Condvar::new(),
        });
        let serving = Arc::clone(&shared);
        thread::spawn(move || {
            for stream in listener.incoming() {
                if serving.lock().has_ended {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let shared = Arc::clone(&serving);
                // It fails only for a `gh` that was killed meanwhile.
                thread::spawn(move || shared.serve(stream).ok());
            }
        });
        Self { address, shared }
    }

    fn answer(&self, address: &str, answer: RestAnswer) {
        let mut state = self.shared.lock();
        state.answers.insert(address.to_owned(), answer);
    }
}

impl Drop for Rest {
    fn drop(&mut self) {
        self.shared.lock().has_ended = true;
        self.shared.changed.notify_all();
        // Wakes the thread that waits for the next connection.
        drop(TcpStream::connect(self.address));
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, RestState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn serve(&self, mut stream: TcpStream) -> io::Result<()> {
        let arguments = received_arguments(&stream)?;
        let mut state = self.lock();
        state.reads.push(arguments.clone());
        let (exit, output) = match asked(&arguments) {
            Some((address, tag)) => {
                state = self
                    .changed
                    .wait_while(state, |state| {
                        !state.has_ended && state.held.contains(address)
                    })
                    .unwrap_or_else(PoisonError::into_inner);
                state.respond(address, tag)
            }
            None => (1, LEAK.to_owned()),
        };
        drop(state);
        stream.write_all(format!("{exit}\n{output}").as_bytes())
    }
}

impl RestState {
    /// The exit code of `gh` and what it prints.
    fn respond(&mut self, address: &str, tag: Option<&str>) -> (u8, String) {
        let body = match self.answers.get(address).cloned() {
            Some(RestAnswer::Printed { exit, output }) => return (exit, output),
            Some(RestAnswer::Body(body)) => Some(body.to_string()),
            None => None,
        };
        if self.remaining == 0 {
            return self.response("403 Forbidden", "", LEAK);
        }
        let Some(body) = body else {
            self.remaining -= 1;
            return self.response("404 Not Found", "", LEAK);
        };
        let mut hasher = DefaultHasher::new();
        body.hash(&mut hasher);
        let current = format!("\"{:016x}\"", hasher.finish());
        // As GitHub does, names the tag of an unchanged answer without its mark of a weak one, and
        // does not count the read.
        if tag.is_some_and(|tag| tag.trim_start_matches("W/") == current) {
            return self.response("304 Not Modified", &format!("Etag: {current}\r\n"), "");
        }
        self.remaining -= 1;
        self.response("200 OK", &format!("Etag: W/{current}\r\n"), &body)
    }

    fn response(&self, status: &str, headers: &str, body: &str) -> (u8, String) {
        let output = format!(
            "HTTP/2.0 {status}\r\n{headers}X-Ratelimit-Limit: {LIMIT}\r\n\
             X-Ratelimit-Remaining: {}\r\nX-Ratelimit-Reset: {}\r\n\r\n{body}",
            self.remaining, self.resets_at
        );
        (exit_code(status), output)
    }
}

fn received_arguments(stream: &TcpStream) -> io::Result<Vec<String>> {
    let mut reader = BufReader::new(stream);
    let mut next = || {
        let mut text = Vec::new();
        reader.read_until(0, &mut text)?;
        if text.pop() != Some(0) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(String::from_utf8_lossy(&text).into_owned())
    };
    let count = next()?.parse().map_err(io::Error::other)?;
    (0..count).map(|_: usize| next()).collect()
}

/// The address and the tag of a read, `None` for arguments that are no such read.
fn asked(arguments: &[String]) -> Option<(&str, Option<&str>)> {
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let rest = arguments.strip_prefix(&[
        "api",
        "--hostname",
        "github.com",
        "--method",
        "GET",
        "--include",
    ])?;
    match rest {
        [address] => Some((address, None)),
        ["-H", header, address] => Some((address, Some(header.strip_prefix("If-None-Match: ")?))),
        _ => None,
    }
}

pub async fn until(mut holds: impl FnMut() -> bool, what: &str) {
    let waiting = async {
        while !holds() {
            tokio::time::sleep(POLL).await;
        }
    };
    assert!(
        tokio::time::timeout(PATIENCE, waiting).await.is_ok(),
        "waited in vain for {what}"
    );
}
