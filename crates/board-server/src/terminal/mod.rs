//! The terminal WebSocket of a browser viewer: the typed frames that cross it, the bounded queue
//! that holds what waits to be sent to one page, the relay between the page and the session host,
//! and the handshake that opens it.

mod endpoint;
mod frames;
mod queue;
mod relay;

pub(crate) use endpoint::open;
