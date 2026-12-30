//! The session host: runs a program on a pseudo-terminal, passes the launching terminal through to it and serves the session's control socket.
//! While the session has a session tag, what a desktop viewer is sent goes through the [`tag_edge`] first; nothing else changes the program's output.

pub mod attach;
pub mod client;
pub mod detach;
pub mod end;
pub mod error_file;
pub mod host;
pub mod ledger;
pub mod list;
pub mod opening_mark;
pub mod presence;
mod private_file;
pub mod protocol;
pub mod pty;
pub mod recording;
pub mod secret;
pub mod session_key;
pub mod shell_record;
pub mod snapshot;
pub mod socket_dir;
pub mod tag_edge;
pub mod terminal;

#[cfg(test)]
mod test_support;

/// A terminal's size in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}
