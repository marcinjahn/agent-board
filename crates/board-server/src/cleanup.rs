//! What the board keeps for sessions that are gone: which of it goes, and its removal.
//!
//! A *dead session* is one whose lifeline nobody holds, whose link names no session host that is
//! there and no start the server remembers. A *leftover* is a file or directory of the board that
//! belongs to nothing any more. Whatever cannot be told counts as in use. A dead session that has a
//! pause stays, however old it is.
//!
//! [`ask_session_hosts`] and [`gather`] find what is in use and [`select`] decides, all without
//! changing anything. [`remove`] looks at each entry again right before it goes. All reading of the
//! state directory and the runtime directory, and all deleting, goes through [`Directories`], and
//! only an [`Entry`] of a [`Selection`] knows the paths it stands for.

mod containment;
mod entry;
mod gathering;
mod removal;
mod selection;
#[cfg(test)]
pub(crate) mod test_support;
mod wire;

pub use containment::{Directories, UnreadableDirectory};
pub use entry::{Entry, Kind};
pub use gathering::{ask_session_hosts, gather};
pub use removal::{Failed, Kept, Outcome, remove};
pub use selection::{
    Criteria, Extent, HeldBack, Present, Selection, SessionHosts, Unclear, select,
};
pub use wire::{CleanupRequest, ListedEntry, Listing, RemovalReport, paused_kept_line};
