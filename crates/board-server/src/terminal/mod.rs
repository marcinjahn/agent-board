//! The terminal WebSocket of a browser viewer: the typed frames that cross it, the bounded queue
//! that holds what waits to be sent to one page, what waits to be written to the session host, the
//! relay between the page and the session host, the arbiter of the terminal's size, and the handshake
//! that opens it.

mod endpoint;
mod frames;
mod outbox;
mod queue;
#[cfg(test)]
mod recorded_sizes;
mod relay;
mod release;
mod size_arbiter;
mod sizes;

pub(crate) use endpoint::{open, open_by_name, sent_ticket};
pub(crate) use sizes::SizeArbiters;
