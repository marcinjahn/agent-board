//! The two clocks of the paired devices, which a test can set.

use std::sync::Arc;
use std::time::Instant;

use jiff::Timestamp;

#[derive(Clone)]
pub(crate) struct Clock {
    /// Says how long a pairing code and a terminal ticket live. Nobody can set it back.
    pub monotonic: Arc<dyn Fn() -> Instant + Send + Sync>,
    /// Says when a device was paired and last used.
    pub wall: Arc<dyn Fn() -> Timestamp + Send + Sync>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            monotonic: Arc::new(Instant::now),
            wall: Arc::new(Timestamp::now),
        }
    }
}
