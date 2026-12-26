//! The usage of the user's Claude subscriptions, read on a timer by another program, `cswap`.

pub(crate) mod answer;
pub(crate) mod collector;
mod label;
mod reading;
mod run;

pub use self::collector::UsageSnapshot;
pub use self::run::{RunFailure, UsageRunSettings};
