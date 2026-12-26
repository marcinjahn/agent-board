//! The terminal WebSocket of a browser viewer: the typed frames that cross it, the bounded queue
//! that holds what waits to be sent to one page, what waits to be written to the session host, the
//! relay between the page and the session host, and the handshake that opens it.

mod endpoint;
mod frames;
mod outbox;
mod queue;
mod relay;
mod release;

pub(crate) use endpoint::{open, open_by_name, sent_ticket};
