//! The terminal WebSocket of a browser viewer: the typed frames that cross it, the bounded queue
//! that holds what waits to be sent to one page, and the relay between the page and the session
//! host.

mod frames;
mod queue;
mod relay;

pub(crate) use relay::{Target, relay};
