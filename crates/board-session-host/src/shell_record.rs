//! What a session host notes of a shell, in `<name>.record` next to the control sockets: who
//! attached to it and when, and how it ended. Nothing that was typed or shown is in it.

use std::io;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::private_file;
use crate::socket_dir::{SessionName, SocketDirectory};

/// The version of the record's form that this build writes.
pub const VERSION: u32 = 1;

/// The record of one shell. It stays when the shell has ended, until another shell of the name
/// starts its own. Readers ignore fields they do not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellRecord {
    pub version: u32,
    #[serde(with = "board_core::time::millis")]
    pub started: Timestamp,
    /// The newest attachments, the oldest of them first.
    pub attachments: Vec<Attachment>,
    /// How many attachments before those were left out.
    pub dropped_attachments: u64,
    /// Absent while the shell runs, and for good when its session host was killed: the end of a
    /// shell that no longer runs is then unknown.
    pub end: Option<End>,
}

/// One viewer's stay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    #[serde(with = "board_core::time::millis")]
    pub at: Timestamp,
    /// The process that connected, when the kernel told it. For a page in a browser that is the
    /// board server.
    pub pid: Option<u32>,
    pub role: AttachedRole,
    #[serde(default, with = "board_core::time::optional_millis")]
    pub left: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachedRole {
    DesktopViewer,
    BoardServer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    #[serde(with = "board_core::time::millis")]
    pub at: Timestamp,
    pub how: HowEnded,
}

/// Why a shell ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HowEnded {
    /// It exited with this code.
    ExitCode(u8),
    /// This signal ended it. Who sent the signal is not known.
    Signal(i32),
    /// Its session host ended it because it was unused for too long.
    IdleLimit,
    /// Its session host was told to end, and ended the shell with it.
    HostToldToEnd,
}

/// Reads the record of shell `name`, if there is one.
///
/// # Errors
///
/// Returns the I/O error when the file cannot be read, and [`io::ErrorKind::InvalidData`] when it
/// is not a record.
pub fn read(directory: &SocketDirectory, name: &SessionName) -> io::Result<Option<ShellRecord>> {
    private_file::read(&directory.record_path(name))
}
