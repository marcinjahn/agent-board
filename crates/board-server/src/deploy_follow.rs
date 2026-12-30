//! Follows the entries of the deploy queue on GitHub, whether or not a session is alive. What is
//! read, how often and what follows from it is decided by the rules in `board_core::deploy_follow`.

mod follower;
mod kept;
mod reads;

use std::sync::Arc;

use board_core::config::Config;
use board_core::deploy_follow::DeployReadings;
use tokio::sync::Notify;

pub(crate) use self::follower::follow_forever;
use self::kept::KeptReadings;

/// What following shares with the requests.
#[derive(Debug, Default)]
pub(crate) struct DeployFollowing {
    kept: KeptReadings,
    /// Told when the queue changed. It keeps the news for a follower that is not waiting yet.
    woken: Notify,
}

impl DeployFollowing {
    /// Opens what an earlier server read, nothing with following switched off. Blocks on the disk.
    pub fn open(config: &Config) -> Self {
        if !config.deploy_follow {
            return Self::default();
        }
        Self {
            kept: KeptReadings::open(config.push.private_directory.as_deref()),
            woken: Notify::new(),
        }
    }

    pub fn readings(&self) -> Arc<DeployReadings> {
        self.kept.get()
    }

    /// Lets the follower look at the queue at once.
    pub fn wake(&self) {
        self.woken.notify_one();
    }
}
