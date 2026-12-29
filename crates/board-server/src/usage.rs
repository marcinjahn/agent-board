//! The usage of the user's Claude subscriptions, read on a timer by another program, `cswap`.

use std::time::Duration;

use jiff::Timestamp;

mod activity;
pub(crate) mod answer;
pub(crate) mod collector;
mod label;
mod reading;
mod run;

pub use self::run::UsageRunSettings;

/// The time from `then` to `now`; none if the clock was set back in between.
fn elapsed(then: Timestamp, now: Timestamp) -> Duration {
    Duration::try_from(now.duration_since(then)).unwrap_or_default()
}
