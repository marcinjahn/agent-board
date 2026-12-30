//! What the kept usage amounts to at one moment. Every answer on the usage is made from it, so that
//! no two of them can disagree.

use std::time::Duration;

use board_core::config::UsageSettings;
use jiff::Timestamp;
use serde::Serialize;

use super::activity::{self, Activities, Activity};
use super::collector::UsageSnapshot;
use super::elapsed;
use super::reading::{Account, AccountStatus, Reading, Usage};

/// A reading that nothing newer has replaced for this many intervals is stale.
const STALE_AFTER_INTERVALS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    NoReadingYet,
    NotAvailable,
    Stale,
    NoAccounts,
    Ok,
}

pub(super) struct Facts<'a> {
    pub(super) state: State,
    /// Why the usage is not available or stale.
    pub(super) reason: Option<String>,
    /// The last reading and the time since it was taken.
    pub(super) last: Option<(&'a Reading, Duration)>,
    /// For how long a rise counts as use.
    pub(super) active_within: Duration,
    pub(super) now: Timestamp,
    activities: &'a Activities,
}

impl<'a> Facts<'a> {
    /// What is known `now`; `None` while the usage is off.
    pub(super) fn of(
        snapshot: &'a UsageSnapshot,
        settings: &UsageSettings,
        now: Timestamp,
    ) -> Option<Self> {
        if !settings.enabled {
            return None;
        }
        let last = snapshot
            .last
            .as_ref()
            .map(|(reading, taken_at)| (reading, elapsed(*taken_at, now)));
        let (state, reason) = state(snapshot, last, settings.refresh);
        Some(Self {
            state,
            reason,
            last,
            active_within: activity::span(settings.refresh),
            now,
            activities: &snapshot.activities,
        })
    }

    /// Whether the figures of `account` are current ones, of a reading that is current itself.
    pub(super) fn is_current(&self, account: &Account) -> bool {
        self.state == State::Ok && matches!(account.status, AccountStatus::Ok(_))
    }

    /// The activity of `account`, where its figures are current enough to tell of it.
    pub(super) fn current_activity(&self, account: &Account) -> Option<&'a Activity> {
        self.activities
            .of(account.slot)
            .filter(|_| self.is_current(account))
    }

    /// Whether `account` is in use; `None` where that is not known.
    pub(super) fn is_active(&self, account: &Account) -> Option<bool> {
        self.current_activity(account)?
            .is_active(self.now, self.active_within)
    }

    /// When the use of `account` was last seen to rise, however old its figures are.
    pub(super) fn last_rise(&self, account: &Account) -> Option<Timestamp> {
        self.activities.of(account.slot)?.rose_at()
    }

    /// How old `usage` of the last reading is by now.
    pub(super) fn age_of(&self, usage: &Usage) -> Option<Duration> {
        let (_, since_reading) = self.last?;
        Some(usage.age?.saturating_add(since_reading))
    }
}

fn state(
    snapshot: &UsageSnapshot,
    last: Option<(&Reading, Duration)>,
    refresh: Duration,
) -> (State, Option<String>) {
    let failure = snapshot.failure.map(|failure| failure.to_string());
    match last {
        None if failure.is_some() => (State::NotAvailable, failure),
        None => (State::NoReadingYet, None),
        Some((_, age)) if age >= refresh.saturating_mul(STALE_AFTER_INTERVALS) => {
            let reason = failure.unwrap_or_else(|| {
                let reason = if snapshot.run_under_way {
                    "run_under_way"
                } else {
                    "no_recent_run"
                };
                reason.to_owned()
            });
            (State::Stale, Some(reason))
        }
        Some((reading, _)) if reading.accounts.is_empty() => (State::NoAccounts, None),
        Some(_) => (State::Ok, None),
    }
}

/// The usage of an account that has one, current or not.
pub(super) fn usage_of(status: &AccountStatus) -> Option<&Usage> {
    match status {
        AccountStatus::Ok(usage) | AccountStatus::Stale(usage) => Some(usage),
        AccountStatus::Error
        | AccountStatus::SignInNeeded
        | AccountStatus::NoCredentials
        | AccountStatus::ApiKey
        | AccountStatus::Unknown => None,
    }
}

/// Why an account has no usage, where its status tells.
pub(super) fn reason_of(status: &AccountStatus) -> Option<&'static str> {
    match status {
        AccountStatus::SignInNeeded => Some("sign in again in cswap"),
        AccountStatus::NoCredentials => Some("no credentials in cswap"),
        AccountStatus::ApiKey => Some("an API key has no subscription limits"),
        AccountStatus::Ok(_)
        | AccountStatus::Stale(_)
        | AccountStatus::Error
        | AccountStatus::Unknown => None,
    }
}
