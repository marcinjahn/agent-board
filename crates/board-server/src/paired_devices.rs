//! The paired devices: how a device is paired with a pairing code, known by its device token from
//! then on, opens a terminal with a terminal ticket, and is revoked.
//!
//! The list of the devices is one file in the private directory, which holds the digests of the
//! tokens. Codes and tickets are in memory only, so they end with the server.

mod clock;
mod list;
mod name;
mod pairing_code;
mod terminal_ticket;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::http::StatusCode;
use board_core::private_directory::PrivateDirectory;
use board_session_host::secret::{DeviceToken, SecretDigest, TerminalTicket};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio_util::sync::CancellationToken;

pub(crate) use self::clock::Clock;
use self::list::{Device, ListError};
use self::pairing_code::PairingCodes;
pub(crate) use self::pairing_code::{Maker, PairingCode};
use self::terminal_ticket::TerminalTickets;

pub(crate) const CODE_LIFE: Duration = pairing_code::LIFE;
pub(crate) const TICKET_LIFE: Duration = terminal_ticket::LIFE;

/// How old the last use in the list may get before it is written again.
const LAST_USE_INTERVAL: Duration = Duration::from_hours(1);

#[derive(Debug, thiserror::Error)]
pub(crate) enum PairingError {
    #[error(
        "this board has no private directory, which it needs for paired devices; set \
         AGENT_BOARD_PRIVATE_DIR and restart the board server"
    )]
    NoPrivateDirectory,
    #[error(
        "{} in the private directory cannot be used, so no device can be paired; the board leaves \
         it as it is and its log says why; mend it or move it away, then restart the board server",
        list::FILE_NAME
    )]
    UnusableList,
    #[error(
        "{} pairing codes are waiting already, which is the most there can be; use one of them, or \
         wait until they expire",
        pairing_code::MAX_LIVE
    )]
    TooManyCodes,
    /// A wrong, a used and an expired code are not told apart.
    #[error(
        "this pairing code is wrong, used or expired; check it, or make a new one with \
         `agent-board pair`"
    )]
    InvalidCode,
    #[error(
        "a wrong pairing code was entered too often, so every code has ended; make a new one with \
         `agent-board pair`"
    )]
    TooManyWrongTries,
    #[error("this device is not paired with this board; pair it again")]
    NotPaired,
    #[error("no paired device has this name")]
    NoSuchDevice,
    #[error("this terminal ticket is wrong, used or expired, or is for another terminal")]
    InvalidTicket,
    #[error(transparent)]
    List(#[from] ListError),
    #[error("cannot make a secret: {0}")]
    Random(#[from] getrandom::Error),
}

impl PairingError {
    /// The status it is answered with; `None` for a failure of the server's own.
    pub const fn status(&self) -> Option<StatusCode> {
        match self {
            Self::NoPrivateDirectory | Self::UnusableList | Self::TooManyCodes => {
                Some(StatusCode::CONFLICT)
            }
            Self::InvalidCode | Self::TooManyWrongTries | Self::InvalidTicket => {
                Some(StatusCode::FORBIDDEN)
            }
            Self::NotPaired => Some(StatusCode::UNAUTHORIZED),
            Self::NoSuchDevice => Some(StatusCode::NOT_FOUND),
            Self::List(_) | Self::Random(_) => None,
        }
    }
}

/// Where the list of the devices is kept.
enum Kept {
    Nowhere,
    In(PrivateDirectory),
    /// In a file that cannot be read, or that a newer version wrote, and that is never overwritten.
    Unusable,
}

/// A paired device as the list shows it.
pub(crate) struct DeviceEntry {
    pub name: String,
    pub paired_on: jiff::civil::Date,
    pub last_use: Option<Timestamp>,
}

/// What redeeming a pairing code gives. The token is told this once.
pub(crate) struct NewDevice {
    pub token: DeviceToken,
    pub name: String,
}

pub(crate) struct PairedDevices {
    kept: Kept,
    clock: Clock,
    shutdown: CancellationToken,
    /// Held over each change of the list from looking at it to having written it, which blocks on
    /// the disk. It is taken before `state`, and never on a request's way to its answer but by the
    /// routes that change the list.
    changing: Mutex<()>,
    /// Held for a moment only, and never while a file is written.
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    devices: Vec<Known>,
    codes: PairingCodes,
    tickets: TerminalTickets,
}

struct Known {
    device: Device,
    last_use_written: Option<Timestamp>,
    /// Cancelled when the device is revoked and when the server stops, which closes the terminals
    /// opened with the device's tickets.
    closing: CancellationToken,
}

impl Known {
    fn new(device: Device, shutdown: &CancellationToken) -> Self {
        Self {
            last_use_written: device.last_use,
            device,
            closing: shutdown.child_token(),
        }
    }
}

impl State {
    fn find(&self, token: &SecretDigest) -> Option<&Known> {
        self.devices
            .iter()
            .find(|known| known.device.token == *token)
    }

    fn list(&self) -> Vec<Device> {
        self.devices
            .iter()
            .map(|known| known.device.clone())
            .collect()
    }
}

impl PairedDevices {
    /// A board that can pair no device.
    pub fn nowhere(shutdown: CancellationToken) -> Self {
        Self {
            kept: Kept::Nowhere,
            clock: Clock::default(),
            shutdown,
            changing: Mutex::default(),
            state: Mutex::default(),
        }
    }

    /// The devices listed in `directory`, which is not made until one is paired. A list that
    /// cannot be used is logged, and the board then knows no device.
    pub fn open(directory: Option<&Path>, clock: Clock, shutdown: CancellationToken) -> Self {
        let mut devices = Vec::new();
        let kept = match directory.map(PrivateDirectory::new) {
            None => Kept::Nowhere,
            Some(directory) => match list::read(&directory) {
                Ok(listed) => {
                    devices = listed;
                    Kept::In(directory)
                }
                Err(error) => {
                    tracing::warn!("no paired device is known: {error}");
                    Kept::Unusable
                }
            },
        };
        let devices = devices
            .into_iter()
            .map(|device| Known::new(device, &shutdown))
            .collect();
        Self {
            kept,
            clock,
            shutdown,
            changing: Mutex::default(),
            state: Mutex::new(State {
                devices,
                ..State::default()
            }),
        }
    }

    pub const fn has_private_directory(&self) -> bool {
        !matches!(self.kept, Kept::Nowhere)
    }

    /// Checks a device token that a request showed and takes the request as a use of the device.
    /// Must be called on a Tokio runtime, which writes the last use to the list apart from the
    /// request.
    pub fn check_token(self: &Arc<Self>, token: &SecretDigest) -> Result<(), PairingError> {
        if self.note_use(token)? {
            let devices = Arc::clone(self);
            tokio::task::spawn_blocking(move || devices.write_last_uses());
        }
        Ok(())
    }

    /// Whether `token` is that of a paired device. Unlike [`PairedDevices::check_token`] it takes
    /// nothing as a use of the device.
    pub fn is_paired(&self, token: &SecretDigest) -> bool {
        self.state().find(token).is_some()
    }

    /// Whether [`PairedDevices::spend_ticket`] would take the ticket, which is not used up here.
    pub fn ticket_stands(&self, text: &str, terminal: &str, shown: Option<&SecretDigest>) -> bool {
        let now = (self.clock.monotonic)();
        let state = self.state();
        state
            .tickets
            .peek(text, terminal, now)
            .filter(|device| shown.is_none_or(|shown| shown == device))
            .is_some_and(|device| state.find(&device).is_some())
    }

    /// Whether the last use of the device is due to be written.
    fn note_use(&self, token: &SecretDigest) -> Result<bool, PairingError> {
        let now = (self.clock.wall)();
        let mut state = self.state();
        let known = state
            .devices
            .iter_mut()
            .find(|known| known.device.token == *token)
            .ok_or(PairingError::NotPaired)?;
        known.device.last_use = Some(now);
        // A clock that was set back counts as well, or the time of the future would stay.
        let is_due = known.last_use_written.is_none_or(|written| {
            now < written || now.duration_since(written).unsigned_abs() >= LAST_USE_INTERVAL
        });
        if is_due {
            // Noted before it is written, so that a disk that fails is not tried at each request.
            known.last_use_written = Some(now);
        }
        Ok(is_due)
    }

    fn write_last_uses(&self) {
        let Ok(directory) = self.directory() else {
            return;
        };
        let _changing = self.changing();
        let devices = self.state().list();
        if let Err(error) = list::write(directory, &devices) {
            tracing::warn!("the last use of a paired device was not written: {error}");
        }
    }

    /// A new pairing code, for a device that gets `name` unless that has nothing to show.
    pub fn make_code(&self, name: Option<&str>, maker: Maker) -> Result<PairingCode, PairingError> {
        self.directory()?;
        let now = (self.clock.monotonic)();
        let mut state = self.state();
        // The device may have been revoked since its token was checked.
        if let Maker::Device(token) = maker
            && state.find(&token).is_none()
        {
            return Err(PairingError::NotPaired);
        }
        state.codes.make(name.and_then(name::cleaned), maker, now)
    }

    /// Pairs a device with the code that `text` shows. The device gets the name given with the
    /// code, else `name`, else a plain one. Blocks on the disk.
    pub fn redeem(&self, text: &str, name: Option<&str>) -> Result<NewDevice, PairingError> {
        let directory = self.directory()?;
        // Looked at before it waits for its turn, so that guesses do not wait on the disk.
        self.find_code(text)?;
        let _changing = self.changing();
        let matched = self.find_code(text)?;
        let token = DeviceToken::random()?;
        let mut devices = self.state().list();
        let in_use: Vec<&str> = devices.iter().map(|device| device.name.as_str()).collect();
        let wanted = matched.name.or_else(|| name.and_then(name::cleaned));
        let device = Device {
            token: token.digest(),
            name: name::unused(wanted, &in_use),
            paired_on: (self.clock.wall)()
                .to_zoned_datetime(TimeZone::system())
                .date(),
            last_use: None,
        };
        devices.push(device.clone());
        list::write(directory, &devices)?;

        let new = NewDevice {
            token,
            name: device.name.clone(),
        };
        let mut state = self.state();
        state.codes.spend(&matched.code);
        state.devices.push(Known::new(device, &self.shutdown));
        Ok(new)
    }

    fn find_code(&self, text: &str) -> Result<pairing_code::Matched, PairingError> {
        let now = (self.clock.monotonic)();
        self.state().codes.find(text, now)
    }

    /// Every device, in the order they were paired.
    pub fn list(&self) -> Result<Vec<DeviceEntry>, PairingError> {
        self.directory()?;
        let devices = self.state().list();
        Ok(devices
            .into_iter()
            .map(|device| DeviceEntry {
                name: device.name,
                paired_on: device.paired_on,
                last_use: device.last_use,
            })
            .collect())
    }

    /// Ends the device called `name`, with its token, its codes, its tickets and the terminals
    /// opened with them, and returns its name as it was listed. Blocks on the disk.
    pub fn revoke(&self, name: &str) -> Result<String, PairingError> {
        let directory = self.directory()?;
        let _changing = self.changing();
        let mut devices = self.state().list();
        let index = devices
            .iter()
            .position(|device| device.name == name)
            .ok_or(PairingError::NoSuchDevice)?;
        let revoked = devices.remove(index);
        list::write(directory, &devices)?;

        let mut state = self.state();
        state.codes.end_those_of(Maker::Device(revoked.token));
        state.tickets.end_those_of(&revoked.token);
        state.devices.retain(|known| {
            let is_kept = known.device.token != revoked.token;
            if !is_kept {
                known.closing.cancel();
            }
            is_kept
        });
        Ok(revoked.name)
    }

    /// A ticket with which the device of `token` opens the terminal at the path `terminal`.
    pub fn make_ticket(
        &self,
        token: &SecretDigest,
        terminal: String,
    ) -> Result<TerminalTicket, PairingError> {
        self.directory()?;
        let now = (self.clock.monotonic)();
        let mut state = self.state();
        if state.find(token).is_none() {
            return Err(PairingError::NotPaired);
        }
        Ok(state.tickets.make(terminal, *token, now)?)
    }

    /// Uses up the ticket that `text` shows at the terminal at the path `terminal`, and returns
    /// what is cancelled when that terminal has to close. A request that shows a device token as
    /// well, `shown`, must be of the device that asked for the ticket.
    pub fn spend_ticket(
        &self,
        text: &str,
        terminal: &str,
        shown: Option<&SecretDigest>,
    ) -> Result<CancellationToken, PairingError> {
        let now = (self.clock.monotonic)();
        let mut state = self.state();
        let device = state
            .tickets
            .spend(text, terminal, now)
            .filter(|device| shown.is_none_or(|shown| shown == device))
            .ok_or(PairingError::InvalidTicket)?;
        // Taken under the same lock under which a device is revoked, so a device revoked from here
        // on closes the terminal, however far its upgrade has come.
        state
            .find(&device)
            .map(|known| known.closing.clone())
            .ok_or(PairingError::InvalidTicket)
    }

    fn directory(&self) -> Result<&PrivateDirectory, PairingError> {
        match &self.kept {
            Kept::Nowhere => Err(PairingError::NoPrivateDirectory),
            Kept::Unusable => Err(PairingError::UnusableList),
            Kept::In(directory) => Ok(directory),
        }
    }

    // A panic under either lock leaves nothing half done that a later request could trip over: the
    // list is replaced whole, and the state is changed only after it.
    fn changing(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
