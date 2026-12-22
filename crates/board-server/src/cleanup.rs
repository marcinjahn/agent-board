//! What the board keeps for sessions that are gone: which of it goes.
//!
//! A *dead session* is one whose lifeline nobody holds, whose link names no session host that is
//! there and no start the server remembers. A *leftover* is a file or directory of the board that
//! belongs to nothing any more. Whatever cannot be told counts as in use.
//!
//! [`select`] decides, and changes nothing. All reading of the state directory and the runtime
//! directory goes through [`Directories`], and only an [`Entry`] of a [`Selection`] knows the paths
//! it stands for.

mod containment;
mod entry;
mod selection;
#[cfg(test)]
mod test_support;

pub use containment::{Directories, UnreadableDirectory};
pub use entry::{Entry, Kind};
pub use selection::{Criteria, Extent, Present, Selection, SessionHosts, Unclear, select};
