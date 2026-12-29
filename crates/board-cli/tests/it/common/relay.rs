//! A relay between the hooks of a session and the board server, which can keep the answers of the
//! first registration reports from the hook.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use super::{Listening, free_port};

/// What the relay does with a registration report it holds.
#[derive(Clone, Copy)]
enum Holding {
    /// The server takes the report, and its answer goes nowhere.
    TakenLate,
    /// The server never hears of the report.
    NeverTaken,
}

/// Passes every request on to the server of a board, connections beside each other, and changes
/// nothing of it but the `Host` header, which has to name the server's own port. A registration
/// report it holds stays unanswered until the hook that sent it has hung up.
pub struct Relay {
    pub port: u16,
    log: Arc<Mutex<Log>>,
    connections: Arc<Mutex<Vec<Connection>>>,
    listening: Option<Listening>,
}

#[derive(Default)]
struct Log {
    /// How many registration reports are still to be held.
    to_hold: usize,
    held: usize,
    passed_on: Vec<String>,
}

struct Connection {
    client: TcpStream,
    server: TcpStream,
    thread: JoinHandle<()>,
}

impl Relay {
    /// A relay to the server on `server_port` that holds nothing.
    pub fn passing(server_port: u16) -> Self {
        Self::start(server_port, Holding::TakenLate, 0)
    }

    /// A relay whose server takes the first `count` registration reports, which stay unanswered.
    pub fn taking_late(server_port: u16, count: usize) -> Self {
        Self::start(server_port, Holding::TakenLate, count)
    }

    /// A relay that does not pass on the first `count` registration reports.
    pub fn never_taking(server_port: u16, count: usize) -> Self {
        Self::start(server_port, Holding::NeverTaken, count)
    }

    fn start(server_port: u16, holding: Holding, count: usize) -> Self {
        let port = free_port();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("the port is free");
        let log = Arc::new(Mutex::new(Log {
            to_hold: count,
            ..Log::default()
        }));
        let connections = Arc::new(Mutex::new(Vec::new()));
        let shared_log = Arc::clone(&log);
        let opened = Arc::clone(&connections);
        let listening = Listening::start(listener, move |client| {
            // Without a server the hook finds its connection closed, as it finds no server.
            let Ok(server) = TcpStream::connect((Ipv4Addr::LOCALHOST, server_port)) else {
                return;
            };
            let relayed = Relayed {
                client: BufReader::new(client.try_clone().expect("the hook's connection")),
                server: BufReader::new(server.try_clone().expect("the server's connection")),
                server_port,
                holding,
                log: Arc::clone(&shared_log),
            };
            // A side that hangs up in the middle of a request ends the connection, nothing else.
            let thread = thread::spawn(move || drop(relayed.pass_requests()));
            opened
                .lock()
                .expect("the connections")
                .push(Connection {
                    client,
                    server,
                    thread,
                });
        });
        Self {
            port,
            log,
            connections,
            listening: Some(listening),
        }
    }

    /// How many registration reports were held. One counts from the moment nothing but the hook
    /// hanging up ends its wait: the server's answer to one that is taken late is there.
    pub fn held(&self) -> usize {
        self.log.lock().expect("the log").held
    }

    /// The method and the path of every request passed on to the server, in order.
    pub fn passed_on(&self) -> Vec<String> {
        self.log.lock().expect("the log").passed_on.clone()
    }

    /// How many registration reports were passed on to the server.
    pub fn reports_passed_on(&self) -> usize {
        self.passed_on()
            .iter()
            .filter(|request| is_registration_report(request))
            .count()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        // First, so that no connection is added behind those that are ended here.
        drop(self.listening.take());
        let connections = std::mem::take(&mut *self.connections.lock().expect("the connections"));
        for connection in connections {
            // One that is closed already needs no end.
            let _ = connection.client.shutdown(Shutdown::Both);
            let _ = connection.server.shutdown(Shutdown::Both);
            let _ = connection.thread.join();
        }
    }
}

/// One connection of a hook, and the relay's own to the server for it.
struct Relayed {
    client: BufReader<TcpStream>,
    server: BufReader<TcpStream>,
    server_port: u16,
    holding: Holding,
    log: Arc<Mutex<Log>>,
}

impl Relayed {
    /// Passes on one request after the other until a side hangs up.
    fn pass_requests(mut self) -> io::Result<()> {
        let result = self.pass_until_closed();
        // The relay keeps a handle of both connections, so dropping these ends neither.
        let _ = self.client.get_ref().shutdown(Shutdown::Both);
        let _ = self.server.get_ref().shutdown(Shutdown::Both);
        result
    }

    fn pass_until_closed(&mut self) -> io::Result<()> {
        while let Some(mut request) = Message::read(&mut self.client, Unmeasured::HasNoBody)? {
            request.set_host(self.server_port);
            let asked = request.method_and_path();
            let hold = is_registration_report(&asked) && self.is_to_be_held();
            if hold && matches!(self.holding, Holding::NeverTaken) {
                return self.wait_for_the_hook_to_hang_up();
            }
            self.log.lock().expect("the log").passed_on.push(asked);
            self.server.get_mut().write_all(&request.bytes())?;
            let answer = Message::read(&mut self.server, Unmeasured::EndsWithTheConnection)?
                .ok_or(io::ErrorKind::UnexpectedEof)?;
            if hold {
                return self.wait_for_the_hook_to_hang_up();
            }
            self.client.get_mut().write_all(&answer.bytes())?;
        }
        Ok(())
    }

    fn is_to_be_held(&self) -> bool {
        let mut log = self.log.lock().expect("the log");
        let hold = log.to_hold > 0;
        log.to_hold = log.to_hold.saturating_sub(1);
        hold
    }

    /// A hook that waits for its answer sends nothing more, so this reads until it hangs up.
    fn wait_for_the_hook_to_hang_up(&mut self) -> io::Result<()> {
        self.log.lock().expect("the log").held += 1;
        io::copy(&mut self.client, &mut io::sink()).map(drop)
    }
}

fn is_registration_report(request: &str) -> bool {
    request.starts_with("POST /api/sessions/") && request.ends_with("/registration")
}

/// What a message without a `Content-Length` means.
#[derive(Clone, Copy)]
enum Unmeasured {
    HasNoBody,
    EndsWithTheConnection,
}

/// A request or an answer, its head as it came.
struct Message {
    /// The first line and the headers, each with its line end, without the blank line.
    head: Vec<String>,
    body: Vec<u8>,
}

impl Message {
    /// The next message, or `None` when the other side hung up before one.
    fn read(from: &mut impl BufRead, unmeasured: Unmeasured) -> io::Result<Option<Self>> {
        let mut head = Vec::new();
        loop {
            let mut line = String::new();
            if from.read_line(&mut line)? == 0 {
                return if head.is_empty() {
                    Ok(None)
                } else {
                    Err(io::ErrorKind::UnexpectedEof.into())
                };
            }
            if line.trim().is_empty() {
                break;
            }
            head.push(line);
        }
        let length = head
            .iter()
            .find_map(|line| header(line, "content-length"))
            .map(|value| value.parse().expect("a length"));
        let mut body = Vec::new();
        match (length, unmeasured) {
            (Some(length), _) => {
                body.resize(length, 0);
                from.read_exact(&mut body)?;
            }
            (None, Unmeasured::HasNoBody) => {}
            (None, Unmeasured::EndsWithTheConnection) => {
                from.read_to_end(&mut body)?;
            }
        }
        Ok(Some(Self { head, body }))
    }

    fn method_and_path(&self) -> String {
        let mut words = self.head[0].split_whitespace();
        let method = words.next().unwrap_or_default();
        let path = words.next().unwrap_or_default();
        format!("{method} {path}")
    }

    fn set_host(&mut self, port: u16) {
        for line in &mut self.head {
            if header(line, "host").is_some() {
                *line = format!("Host: {}:{port}\r\n", Ipv4Addr::LOCALHOST);
            }
        }
    }

    fn bytes(&self) -> Vec<u8> {
        [self.head.concat().as_bytes(), b"\r\n", &self.body].concat()
    }
}

/// The value of the header `name` if `line` is that header.
fn header<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (key, value) = line.split_once(':')?;
    key.eq_ignore_ascii_case(name).then(|| value.trim())
}
