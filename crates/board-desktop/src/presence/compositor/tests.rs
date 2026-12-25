//! The source against a compositor of the tests' own: a socket in a temporary directory that
//! speaks the few messages the source needs and records every request.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;

use tempfile::TempDir;

use super::Presence::{AtHost, Away, NoSignal};
use super::*;

const AWAY_AFTER: Duration = Duration::from_secs(120);
const SOON: Duration = Duration::from_secs(10);
const QUICK_RETRY: Duration = Duration::from_millis(20);
/// Longer than any test runs.
const NO_RETRY: Duration = Duration::from_secs(3600);

const SEAT: (&str, u32) = ("wl_seat", 9);
const NOTIFIER: (&str, u32) = ("ext_idle_notifier_v1", 2);

/// The object every connection has from its start.
const DISPLAY_OBJECT: u32 = 1;

struct Compositor {
    directory: TempDir,
    listener: UnixListener,
}

impl Compositor {
    fn new() -> Self {
        Self::named("wayland-7")
    }

    fn named(name: &str) -> Self {
        let directory = TempDir::new().expect("temporary directory");
        let listener = listen(&directory.path().join(name));
        Self {
            directory,
            listener,
        }
    }

    fn search(&self) -> SocketSearch {
        SocketSearch {
            display: Some("wayland-7".into()),
            runtime_directory: Some(self.directory.path().into()),
            systemctl: None,
        }
    }

    fn accept(&self) -> Client {
        let started = Instant::now();
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).expect("blocking stream");
                    stream.set_read_timeout(Some(SOON)).expect("read timeout");
                    return Client { stream };
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    assert!(started.elapsed() < SOON, "nothing connected");
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("cannot accept: {error}"),
            }
        }
    }

    /// Accepts a connection and sets the signal up on it.
    fn accept_and_set_up(&self) -> (Client, Signal) {
        let mut client = self.accept();
        let signal = client.set_up(&[SEAT, NOTIFIER]);
        (client, signal)
    }
}

fn listen(path: &Path) -> UnixListener {
    let listener = UnixListener::bind(path).expect("socket is bound");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    listener
}

#[derive(Debug)]
struct Request {
    object: u32,
    opcode: u16,
    body: Vec<u8>,
}

impl Request {
    fn word(&self, index: usize) -> u32 {
        let bytes = self.body[index * 4..][..4].try_into().expect("a word");
        u32::from_ne_bytes(bytes)
    }
}

/// What the source asked for while the signal was set up.
struct Signal {
    notification: u32,
    /// The interfaces bound, with their versions.
    bound: Vec<(String, u32)>,
    /// The opcode of the request at the notifier: 1 heeds idle inhibitors, 2 is input only.
    opcode: u16,
    timeout: u32,
}

struct Client {
    stream: UnixStream,
}

impl Client {
    fn request(&mut self) -> Request {
        let mut header = [0; 8];
        self.stream.read_exact(&mut header).expect("a request");
        let object = u32::from_ne_bytes(header[..4].try_into().expect("a word"));
        let rest = u32::from_ne_bytes(header[4..].try_into().expect("a word"));
        let mut body = vec![0; (rest >> 16) as usize - 8];
        self.stream.read_exact(&mut body).expect("its arguments");
        Request {
            object,
            opcode: u16::try_from(rest & 0xffff).expect("two bytes"),
            body,
        }
    }

    fn event(&mut self, object: u32, opcode: u16, body: &[u8]) {
        let size = u32::try_from(body.len() + 8).expect("a short event");
        let mut message = object.to_ne_bytes().to_vec();
        message.extend(((size << 16) | u32::from(opcode)).to_ne_bytes());
        message.extend(body);
        self.stream.write_all(&message).expect("event is sent");
    }

    /// Reads the request for the globals and the sync after it, and lists `globals`, which are
    /// named by their place, from 1. Returns the registry's object.
    fn list_globals(&mut self, globals: &[(&str, u32)]) -> u32 {
        let get_registry = self.request();
        assert_eq!(
            (get_registry.object, get_registry.opcode),
            (DISPLAY_OBJECT, 1)
        );
        let registry = get_registry.word(0);
        for (name, (interface, version)) in (1_u32..).zip(globals) {
            let body = [
                &name.to_ne_bytes()[..],
                &string(interface),
                &version.to_ne_bytes(),
            ]
            .concat();
            self.event(registry, 0, &body);
        }
        self.answer_sync();
        registry
    }

    fn answer_sync(&mut self) {
        let sync = self.request();
        assert_eq!((sync.object, sync.opcode), (DISPLAY_OBJECT, 0));
        self.event(sync.word(0), 0, &[0; 4]);
    }

    /// Reads what the source binds and the request for the signal.
    fn signal_request(&mut self, registry: u32) -> Signal {
        let mut bound = Vec::new();
        loop {
            let request = self.request();
            if request.object != registry {
                return Signal {
                    notification: request.word(0),
                    bound,
                    opcode: request.opcode,
                    timeout: request.word(1),
                };
            }
            let length = request.word(1) as usize;
            let interface = String::from_utf8(request.body[8..][..length - 1].to_vec());
            let version = request.word(2 + length.div_ceil(4));
            bound.push((interface.expect("UTF-8"), version));
        }
    }

    fn set_up(&mut self, globals: &[(&str, u32)]) -> Signal {
        let registry = self.list_globals(globals);
        let signal = self.signal_request(registry);
        self.answer_sync();
        signal
    }

    fn idled(&mut self, signal: &Signal) {
        self.event(signal.notification, 0, &[]);
    }

    fn resumed(&mut self, signal: &Signal) {
        self.event(signal.notification, 1, &[]);
    }

    /// Asserts that the source ended this connection and asked for nothing more on it.
    fn assert_left(&mut self) {
        let mut rest = Vec::new();
        self.stream.read_to_end(&mut rest).expect("the end");
        assert!(rest.is_empty(), "the source asked for more: {rest:?}");
    }
}

/// A string argument: its length with the final zero, and its bytes filled up to whole words.
fn string(text: &str) -> Vec<u8> {
    let length = text.len() + 1;
    let mut bytes = u32::try_from(length).expect("short").to_ne_bytes().to_vec();
    bytes.extend(text.as_bytes());
    bytes.resize(4 + length.next_multiple_of(4), 0);
    bytes
}

fn start(search: SocketSearch, retry: Duration) -> CompositorIdle {
    CompositorIdle::start_retrying(search, AWAY_AFTER, retry).expect("source starts")
}

#[track_caller]
fn wait_for(source: &CompositorIdle, expected: Presence) {
    let started = Instant::now();
    while source.presence() != expected {
        assert!(
            started.elapsed() < SOON,
            "{:?} instead of {expected:?}",
            source.presence()
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[track_caller]
fn assert_ends_within_a_second(source: CompositorIdle) {
    let started = Instant::now();
    source.stop();
    wait_for(&source, NoSignal);
    drop(source);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn the_user_is_at_the_host_until_idled_and_again_after_resumed() {
    let compositor = Compositor::new();
    let source = start(compositor.search(), NO_RETRY);
    let (mut client, signal) = compositor.accept_and_set_up();
    wait_for(&source, AtHost);

    client.idled(&signal);
    wait_for(&source, Away);
    client.resumed(&signal);
    wait_for(&source, AtHost);
    client.idled(&signal);
    wait_for(&source, Away);
}

#[test]
fn only_a_seat_and_input_idleness_for_the_time_in_milliseconds_are_asked_for() {
    let compositor = Compositor::new();
    let source = start(compositor.search(), NO_RETRY);
    let mut client = compositor.accept();
    let signal = client.set_up(&[
        ("wl_compositor", 6),
        ("wl_output", 4),
        SEAT,
        ("ext_session_lock_manager_v1", 1),
        NOTIFIER,
    ]);
    wait_for(&source, AtHost);

    assert_eq!(
        signal.bound,
        [
            ("wl_seat".to_owned(), 1),
            ("ext_idle_notifier_v1".to_owned(), 2)
        ]
    );
    assert_eq!((signal.opcode, signal.timeout), (2, 120_000));
    source.stop();
    client.assert_left();
}

#[test]
fn a_notifier_of_version_1_is_asked_for_plain_idleness() {
    let compositor = Compositor::new();
    let source = start(compositor.search(), NO_RETRY);
    let mut client = compositor.accept();
    let signal = client.set_up(&[SEAT, ("ext_idle_notifier_v1", 1)]);

    assert_eq!(signal.bound[1], ("ext_idle_notifier_v1".to_owned(), 1));
    assert_eq!((signal.opcode, signal.timeout), (1, 120_000));
    wait_for(&source, AtHost);
    client.idled(&signal);
    wait_for(&source, Away);
}

#[test]
fn a_closed_socket_is_no_signal_until_it_is_back() {
    let mut compositor = Compositor::new();
    let path = compositor.directory.path().join("wayland-7");
    let source = start(compositor.search(), QUICK_RETRY);
    let (mut client, signal) = compositor.accept_and_set_up();
    client.idled(&signal);
    wait_for(&source, Away);

    fs::remove_file(&path).expect("socket is removed");
    drop(client);
    wait_for(&source, NoSignal);

    compositor.listener = listen(&path);
    let (_client, _) = compositor.accept_and_set_up();
    wait_for(&source, AtHost);
}

#[test]
fn a_compositor_without_a_notifier_or_a_seat_is_left_and_tried_again() {
    for globals in [&[SEAT][..], &[NOTIFIER], &[]] {
        let compositor = Compositor::new();
        let source = start(compositor.search(), QUICK_RETRY);
        let mut client = compositor.accept();
        client.list_globals(globals);
        client.assert_left();
        assert_eq!(source.presence(), NoSignal);

        let (_client, _) = compositor.accept_and_set_up();
        wait_for(&source, AtHost);
    }
}

#[test]
fn a_seat_or_notifier_that_goes_away_ends_the_signal() {
    for name in [1_u32, 2] {
        let compositor = Compositor::new();
        let source = start(compositor.search(), NO_RETRY);
        let mut client = compositor.accept();
        let registry = client.list_globals(&[SEAT, NOTIFIER]);
        client.signal_request(registry);
        client.answer_sync();
        wait_for(&source, AtHost);

        client.event(registry, 1, &name.to_ne_bytes());
        wait_for(&source, NoSignal);
    }
}

#[test]
fn a_protocol_error_is_no_signal_and_a_new_connection_follows() {
    let compositor = Compositor::new();
    let source = start(compositor.search(), QUICK_RETRY);
    let (mut client, _) = compositor.accept_and_set_up();
    wait_for(&source, AtHost);

    let error = [
        &DISPLAY_OBJECT.to_ne_bytes()[..],
        &0_u32.to_ne_bytes(),
        &string("made up"),
    ]
    .concat();
    client.event(DISPLAY_OBJECT, 0, &error);
    client.assert_left();

    let (_client, _) = compositor.accept_and_set_up();
    wait_for(&source, AtHost);
}

#[test]
fn without_a_socket_there_is_no_signal_until_one_appears() {
    let directory = TempDir::new().expect("temporary directory");
    let path = directory.path().join("wayland-7");
    let search = SocketSearch {
        display: Some(path.clone().into()),
        ..SocketSearch::default()
    };
    let source = start(search, QUICK_RETRY);
    thread::sleep(QUICK_RETRY * 3);
    assert_eq!(source.presence(), NoSignal);

    let compositor = Compositor {
        listener: listen(&path),
        directory,
    };
    let (_client, _) = compositor.accept_and_set_up();
    wait_for(&source, AtHost);
}

#[test]
fn the_source_ends_within_a_second_whatever_it_waits_for() {
    let compositor = Compositor::new();
    let connected = start(compositor.search(), NO_RETRY);
    let (_client, _) = compositor.accept_and_set_up();
    wait_for(&connected, AtHost);
    assert_ends_within_a_second(connected);

    let unanswered = start(compositor.search(), NO_RETRY);
    let _client = compositor.accept();
    assert_ends_within_a_second(unanswered);

    let retrying = start(SocketSearch::default(), NO_RETRY);
    thread::sleep(Duration::from_millis(50));
    assert_ends_within_a_second(retrying);
}

mod search {
    use super::*;

    /// A `systemctl` whose user manager has `variables`.
    fn systemctl(directory: &Path, variables: &str) -> PathBuf {
        let path = directory.join("systemctl");
        fs::write(&path, format!("#!/bin/sh\ncat <<'END'\n{variables}\nEND\n"))
            .expect("script is written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("mode is set");
        path
    }

    #[track_caller]
    fn assert_finds(search: &SocketSearch, compositor: &Compositor) {
        let _stream = search.connect().expect("a connection");
        compositor.accept();
    }

    #[test]
    fn the_own_variables_come_before_the_user_managers() {
        let own = Compositor::new();
        let managers = Compositor::new();
        let runtime_directory = managers.directory.path();
        let variables = format!(
            "WAYLAND_DISPLAY=wayland-7\nXDG_RUNTIME_DIR={}",
            runtime_directory.display()
        );
        let systemctl = Some(systemctl(runtime_directory, &variables));

        let with_own = SocketSearch {
            systemctl: systemctl.clone(),
            ..own.search()
        };
        assert_finds(&with_own, &own);
        let without_own = SocketSearch {
            systemctl,
            ..SocketSearch::default()
        };
        assert_finds(&without_own, &managers);
    }

    #[test]
    fn each_variable_missing_here_is_taken_from_the_user_manager() {
        let compositor = Compositor::new();
        let path = compositor.directory.path();
        let display_only = systemctl(path, "WAYLAND_DISPLAY=wayland-7");
        assert_finds(
            &SocketSearch {
                display: None,
                systemctl: Some(display_only),
                ..compositor.search()
            },
            &compositor,
        );
        let directory_only = systemctl(path, &format!("XDG_RUNTIME_DIR={}", path.display()));
        assert_finds(
            &SocketSearch {
                runtime_directory: None,
                systemctl: Some(directory_only),
                ..compositor.search()
            },
            &compositor,
        );
    }

    #[test]
    fn without_a_name_the_default_one_in_the_runtime_directory_is_used() {
        let compositor = Compositor::named("wayland-0");
        for display in [None, Some(OsString::new())] {
            let search = SocketSearch {
                display,
                ..compositor.search()
            };
            assert_finds(&search, &compositor);
        }
    }

    #[test]
    fn a_name_without_a_runtime_directory_finds_nothing() {
        let search = SocketSearch {
            display: Some("wayland-7".into()),
            ..SocketSearch::default()
        };
        assert!(search.connect().is_none());
    }
}
