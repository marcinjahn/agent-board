//! The compositor's idle signal: `ext_idle_notifier_v1` tells when there was no input for a given
//! time and when there is input again.
//!
//! The client asks for that signal and nothing else: no surface, input device, output or lock.

use std::ffi::OsString;
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::net::{
    AddressFamily, RecvFlags, SocketAddrUnix, SocketFlags, SocketType, connect, recv, socket_with,
};
use wayland_client::backend::WaylandError;
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, DispatchError, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{
    self, ExtIdleNotificationV1,
};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

use super::{Presence, PresenceSource};
use crate::user_manager::{UserEnvironment, find_program_in};

const NAME: &str = "the compositor's idle signal";

/// How long after a lost or failed connection the next one is tried.
const RETRY: Duration = Duration::from_secs(30);

/// How long the compositor may take to set the signal up.
const SETUP: Duration = Duration::from_secs(5);

/// How long `systemctl` may take. It bounds how long a source that was told to stop goes on.
const SYSTEMCTL: Duration = Duration::from_millis(500);

const DISPLAY: &str = "WAYLAND_DISPLAY";
const RUNTIME_DIRECTORY: &str = "XDG_RUNTIME_DIR";
const DEFAULT_DISPLAY: &str = "wayland-0";

/// Where the compositor's socket is looked for: first by the variables given here, then by those
/// of the user manager, then under the default name in the runtime directory.
#[derive(Debug, Clone, Default)]
pub struct SocketSearch {
    /// `WAYLAND_DISPLAY`: a name in the runtime directory, or an absolute path.
    pub display: Option<OsString>,
    /// `XDG_RUNTIME_DIR`.
    pub runtime_directory: Option<OsString>,
    /// The `systemctl` that is asked for the user manager's variables, `None` to not ask.
    pub systemctl: Option<PathBuf>,
}

impl SocketSearch {
    /// The search with the variables of this process and the `systemctl` on its `PATH`.
    #[must_use]
    pub fn of_this_process() -> Self {
        Self {
            display: std::env::var_os(DISPLAY),
            runtime_directory: std::env::var_os(RUNTIME_DIRECTORY),
            systemctl: std::env::var_os("PATH")
                .and_then(|path| find_program_in(&path, "systemctl")),
        }
    }

    /// Connects to the first socket that takes a connection. The user manager is asked anew each
    /// time, as the desktop may have started since, and only when it is needed.
    fn connect(&self) -> Option<UnixStream> {
        let own_directory = directory(self.runtime_directory.clone());
        if let Some(stream) = socket(self.display.clone(), own_directory.as_deref())
            .and_then(|path| connect_to(&path).ok())
        {
            return Some(stream);
        }
        let manager = self
            .systemctl
            .as_deref()
            .and_then(|systemctl| UserEnvironment::read(systemctl, SYSTEMCTL).ok())
            .unwrap_or_default();
        let variable = |name| manager.get(name).map(OsString::from);
        let runtime_directory = own_directory.or_else(|| directory(variable(RUNTIME_DIRECTORY)));
        [
            // Needed again for a name of this process in the user manager's directory.
            self.display.clone(),
            variable(DISPLAY),
            Some(DEFAULT_DISPLAY.into()),
        ]
        .into_iter()
        .filter_map(|display| socket(display, runtime_directory.as_deref()))
        .find_map(|path| connect_to(&path).ok())
    }
}

fn directory(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

fn socket(display: Option<OsString>, runtime_directory: Option<&Path>) -> Option<PathBuf> {
    let display = PathBuf::from(display.filter(|display| !display.is_empty())?);
    if display.is_absolute() {
        return Some(display);
    }
    Some(runtime_directory?.join(display))
}

/// Unlike [`UnixStream::connect`], fails instead of waiting when the socket's owner takes no
/// connections.
fn connect_to(path: &Path) -> io::Result<UnixStream> {
    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?;
    connect(&socket, &SocketAddrUnix::new(path)?)?;
    Ok(UnixStream::from(socket))
}

/// The user's presence by the compositor's idle signal, followed on a thread of its own. The
/// thread ends when the source is stopped or dropped.
pub struct CompositorIdle {
    presence: Arc<Mutex<Presence>>,
    /// The thread watches the other end, which this one's shutdown wakes.
    stop: UnixStream,
    thread: Option<JoinHandle<()>>,
}

impl CompositorIdle {
    /// Starts following the signal. The user is away after `away_after` without input.
    ///
    /// # Errors
    ///
    /// Returns the error of creating the thread or the socket pair that stops it.
    pub fn start(search: SocketSearch, away_after: Duration) -> io::Result<Self> {
        Self::start_retrying(search, away_after, RETRY)
    }

    fn start_retrying(
        search: SocketSearch,
        away_after: Duration,
        retry: Duration,
    ) -> io::Result<Self> {
        let presence = Arc::new(Mutex::new(Presence::NoSignal));
        let (stop, stopped) = UnixStream::pair()?;
        let follower = Follower {
            search,
            away_after,
            retry,
            presence: Arc::clone(&presence),
            stopped,
        };
        let thread = thread::Builder::new()
            .name("presence".to_owned())
            .spawn(move || follower.run())?;
        Ok(Self {
            presence,
            stop,
            thread: Some(thread),
        })
    }
}

impl PresenceSource for CompositorIdle {
    fn name(&self) -> &'static str {
        NAME
    }

    fn presence(&self) -> Presence {
        *self.presence.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stop(&self) {
        // It fails only when the thread has already ended.
        drop(self.stop.shutdown(std::net::Shutdown::Both));
    }
}

impl Drop for CompositorIdle {
    fn drop(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Why there is no signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
enum Lost {
    #[error("no compositor socket takes a connection")]
    NoSocket,
    #[error("the compositor did not answer in time")]
    NoAnswer,
    #[error("the compositor has no idle notifier")]
    NoNotifier,
    #[error("the compositor has no seat")]
    NoSeat,
    #[error("the compositor reported a protocol error")]
    ProtocolError,
    #[error("the connection ended")]
    Closed,
}

impl From<WaylandError> for Lost {
    fn from(error: WaylandError) -> Self {
        match error {
            WaylandError::Protocol(_) => Self::ProtocolError,
            WaylandError::Io(_) => Self::Closed,
        }
    }
}

impl From<DispatchError> for Lost {
    fn from(error: DispatchError) -> Self {
        match error {
            DispatchError::BadMessage { .. } => Self::ProtocolError,
            DispatchError::Backend(error) => error.into(),
        }
    }
}

/// What a wait ended with.
enum Woken {
    Stopped,
    Readable,
    TimedOut,
}

struct Follower {
    search: SocketSearch,
    away_after: Duration,
    retry: Duration,
    presence: Arc<Mutex<Presence>>,
    stopped: UnixStream,
}

impl Follower {
    fn run(self) {
        // Set while the lack of a signal has been logged, so that retries stay silent.
        let mut reported = false;
        loop {
            let followed = match self.search.connect() {
                Some(stream) => self.follow(stream, &mut reported),
                None => Err(Lost::NoSocket),
            };
            self.set(Presence::NoSignal);
            let Err(reason) = followed else { return };
            if !reported {
                tracing::warn!("no signal of the user's presence: {reason}");
                reported = true;
            }
            if !matches!(self.wait(None, Some(self.retry)), Ok(Woken::TimedOut)) {
                return;
            }
        }
    }

    fn set(&self, presence: Presence) {
        *self.presence.lock().unwrap_or_else(PoisonError::into_inner) = presence;
    }

    /// Follows one connection until the source is stopped or the signal is lost.
    fn follow(&self, stream: UnixStream, reported: &mut bool) -> Result<(), Lost> {
        // Its only error is a missing system library, which this backend does not use.
        let connection = Connection::from_socket(stream).map_err(|_| Lost::Closed)?;
        let mut queue = connection.new_event_queue::<Session>();
        let mut session = Session::new(self.away_after);
        let display = connection.display();
        display.get_registry(&queue.handle(), ());
        display.sync(&queue.handle(), Setup::GlobalsListed);

        let give_up = Instant::now() + SETUP;
        let mut followed = false;
        loop {
            queue.dispatch_pending(&mut session)?;
            if let Some(reason) = session.lost {
                return Err(reason);
            }
            if let Some(presence) = session.presence {
                self.set(presence);
                if !followed {
                    tracing::info!("connected to {NAME}");
                    followed = true;
                    *reported = false;
                }
            }
            queue.flush()?;
            let Some(events) = queue.prepare_read() else {
                continue;
            };
            let limit = (!followed).then(|| give_up.saturating_duration_since(Instant::now()));
            match self
                .wait(Some(events.connection_fd()), limit)
                .map_err(|_| Lost::Closed)?
            {
                Woken::Stopped => return Ok(()),
                Woken::TimedOut => return Err(Lost::NoAnswer),
                Woken::Readable => {}
            }
            // The library prints an end it reads itself to standard error.
            if has_ended(events.connection_fd()) {
                return Err(Lost::Closed);
            }
            match events.read() {
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error.into()),
                Ok(_) => {}
            }
        }
    }

    /// Waits until the source is stopped, `connection` can be read or `limit` has passed.
    fn wait(
        &self,
        connection: Option<BorrowedFd<'_>>,
        limit: Option<Duration>,
    ) -> io::Result<Woken> {
        let deadline = limit.map(|limit| Instant::now() + limit);
        let mut watched = vec![PollFd::from_borrowed_fd(
            self.stopped.as_fd(),
            PollFlags::IN,
        )];
        watched.extend(connection.map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN)));
        loop {
            let remaining = deadline
                .map(|deadline| deadline.saturating_duration_since(Instant::now()))
                .map(Timespec::try_from)
                .transpose()
                .map_err(io::Error::other)?;
            match poll(&mut watched, remaining.as_ref()) {
                Err(Errno::INTR) => {}
                Err(error) => return Err(error.into()),
                Ok(0) => return Ok(Woken::TimedOut),
                Ok(_) if !watched[0].revents().is_empty() => return Ok(Woken::Stopped),
                Ok(_) => return Ok(Woken::Readable),
            }
        }
    }
}

fn has_ended(connection: BorrowedFd<'_>) -> bool {
    let mut byte = [0_u8; 1];
    let flags = RecvFlags::PEEK | RecvFlags::DONTWAIT;
    !matches!(
        recv(connection, &mut byte[..], flags),
        Ok((1.., _)) | Err(Errno::AGAIN | Errno::INTR)
    )
}

/// The compositor's answers to `wl_display.sync`, each sent after everything asked before it.
#[derive(Debug, Clone, Copy)]
enum Setup {
    GlobalsListed,
    SignalRequested,
}

/// A global object of the compositor.
#[derive(Debug, Clone, Copy)]
struct Global {
    name: u32,
    version: u32,
}

/// What one connection has told so far.
struct Session {
    away_after: Duration,
    seat: Option<Global>,
    notifier: Option<Global>,
    registry: Option<WlRegistry>,
    presence: Option<Presence>,
    lost: Option<Lost>,
}

impl Session {
    fn new(away_after: Duration) -> Self {
        Self {
            away_after,
            seat: None,
            notifier: None,
            registry: None,
            presence: None,
            lost: None,
        }
    }

    fn request_signal(&self, handle: &QueueHandle<Self>) -> Result<(), Lost> {
        let registry = self.registry.as_ref().ok_or(Lost::NoNotifier)?;
        let notifier = self.notifier.ok_or(Lost::NoNotifier)?;
        let seat = self.seat.ok_or(Lost::NoSeat)?;
        let seat: WlSeat = registry.bind(seat.name, 1, handle, ());
        let notifier: ExtIdleNotifierV1 =
            registry.bind(notifier.name, notifier.version.min(2), handle, ());
        let timeout = u32::try_from(self.away_after.as_millis()).unwrap_or(u32::MAX);
        if notifier.version() >= 2 {
            notifier.get_input_idle_notification(timeout, &seat, handle, ());
        } else {
            // It also counts a playing video as activity; version 1 has nothing better.
            notifier.get_idle_notification(timeout, &seat, handle, ());
        }
        Ok(())
    }
}

impl Dispatch<WlRegistry, ()> for Session {
    fn event(
        session: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                session.registry.get_or_insert_with(|| registry.clone());
                let global = Global { name, version };
                if interface == WlSeat::interface().name {
                    session.seat.get_or_insert(global);
                } else if interface == ExtIdleNotifierV1::interface().name {
                    session.notifier.get_or_insert(global);
                }
            }
            // The signal would stay silent from here on, which looks like a user at the host.
            wl_registry::Event::GlobalRemove { name } => {
                if session.seat.is_some_and(|seat| seat.name == name) {
                    session.lost = Some(Lost::NoSeat);
                } else if session.notifier.is_some_and(|global| global.name == name) {
                    session.lost = Some(Lost::NoNotifier);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlCallback, Setup> for Session {
    fn event(
        session: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        step: &Setup,
        connection: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if !matches!(event, wl_callback::Event::Done { .. }) {
            return;
        }
        match step {
            Setup::GlobalsListed => match session.request_signal(handle) {
                Ok(()) => {
                    connection.display().sync(handle, Setup::SignalRequested);
                }
                Err(reason) => session.lost = Some(reason),
            },
            Setup::SignalRequested => {
                session.presence.get_or_insert(Presence::AtHost);
            }
        }
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for Session {
    fn event(
        session: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => session.presence = Some(Presence::Away),
            ext_idle_notification_v1::Event::Resumed => session.presence = Some(Presence::AtHost),
            _ => {}
        }
    }
}

delegate_noop!(Session: ignore WlSeat);
delegate_noop!(Session: ignore ExtIdleNotifierV1);

#[cfg(test)]
mod tests;
