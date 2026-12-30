//! Which notices are due for which device. Nothing here reads or sends anything: the boards, the
//! devices, the user's presence and the time are all given.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use board_core::notices::{Kind, Notice};
use jiff::Timestamp;
use tokio::time::Instant;

use super::subscriptions::{Subscription, SubscriptionId, Switches};

/// How long a notice must hold before it is sent. What begins for the same session in the same
/// kind meanwhile is sent with it.
const HOLD: Duration = Duration::from_secs(10);

/// What the boards say at one moment.
#[derive(Debug, Default)]
pub(crate) struct Waiting {
    pub notices: Vec<Notice>,
    /// The sessions of which it is not known what waits, as their board cannot be read or shown.
    pub unknown: HashSet<String>,
}

/// A notice to send to one device, with only the entries that are new to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Due {
    pub device: SubscriptionId,
    pub notice: Notice,
    /// Tells this notice from a later one of the same things, which ended and began again.
    handed_out_at: Instant,
}

/// What each device knows of what waits.
#[derive(Debug, Default)]
pub(crate) struct Decisions {
    devices: HashMap<SubscriptionId, Device>,
    notices: Vec<Notice>,
}

#[derive(Debug)]
struct Device {
    subscribed_at: Timestamp,
    /// By the key of the notice. A key that no longer waits is forgotten, so it is new when it
    /// comes back.
    keys: HashMap<String, Key>,
}

#[derive(Debug)]
struct Key {
    sid: String,
    state: KeyState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyState {
    /// Not to be sent: it waited before the device subscribed, was shown there already, or is of a
    /// kind that is switched off.
    Known,
    Held {
        since: Instant,
    },
    HandedOut {
        since: Instant,
        at: Instant,
    },
}

impl Decisions {
    /// Takes in what waits now. All of it is known to a device seen for the first time.
    pub fn observe(&mut self, devices: &[Subscription], waiting: Waiting, now: Instant) {
        self.devices
            .retain(|id, _| devices.iter().any(|device| device.id == *id));
        for subscription in devices {
            match self.devices.get_mut(&subscription.id) {
                Some(device) if device.subscribed_at == subscription.created_at => {
                    device.observe(&waiting, subscription.switches, now);
                }
                _ => {
                    self.devices
                        .insert(subscription.id.clone(), Device::new(subscription, &waiting));
                }
            }
        }
        self.notices = waiting.notices;
    }

    /// Takes in that `device` showed `notices`, so that nothing of them is sent to it, also not by
    /// a retry under way. Does nothing for a device not observed yet.
    pub fn mark_shown(&mut self, device: &SubscriptionId, notices: &[Notice]) {
        if let Some(device) = self.devices.get_mut(device) {
            device.know(notices);
        }
    }

    /// The notices to send now, each of which is given out once. While the user is not away there
    /// are none, and what is due stays held.
    pub fn take_due(&mut self, away: bool, now: Instant) -> Vec<Due> {
        if !away {
            return Vec::new();
        }
        let mut all = Vec::new();
        for (id, device) in &mut self.devices {
            for notice in &self.notices {
                let Some(notice) = device.due_part(notice, now) else {
                    continue;
                };
                device.change(&notice, |state| match state {
                    KeyState::Held { since } => Some(KeyState::HandedOut { since, at: now }),
                    KeyState::Known | KeyState::HandedOut { .. } => None,
                });
                all.push(Due {
                    device: id.clone(),
                    notice,
                    handed_out_at: now,
                });
            }
        }
        all
    }

    /// The part of a notice given out that still waits, `None` when nothing of it does.
    pub fn still_waiting(&self, due: &Due) -> Option<Notice> {
        let device = self.devices.get(&due.device)?;
        due.notice.with_entries(|key| {
            matches!(device.state(key), Some(KeyState::HandedOut { at, .. }) if at == due.handed_out_at)
        })
    }

    /// Takes back a notice that was given out and not sent, to give it out again.
    pub fn take_back(&mut self, due: &Due) {
        let Some(device) = self.devices.get_mut(&due.device) else {
            return;
        };
        device.change(&due.notice, |state| match state {
            KeyState::HandedOut { since, at } if at == due.handed_out_at => {
                Some(KeyState::Held { since })
            }
            _ => None,
        });
    }
}

impl Device {
    fn new(subscription: &Subscription, waiting: &Waiting) -> Self {
        let mut device = Self {
            subscribed_at: subscription.created_at,
            keys: HashMap::new(),
        };
        device.know(&waiting.notices);
        device
    }

    fn know(&mut self, notices: &[Notice]) {
        for notice in notices {
            for key in &notice.keys {
                self.keys
                    .insert(key.clone(), Key::new(notice, KeyState::Known));
            }
        }
    }

    fn observe(&mut self, waiting: &Waiting, switches: Switches, now: Instant) {
        let current: HashSet<&str> = waiting
            .notices
            .iter()
            .flat_map(|notice| &notice.keys)
            .map(String::as_str)
            .collect();
        self.keys.retain(|key, held| {
            current.contains(key.as_str()) || waiting.unknown.contains(&held.sid)
        });
        for notice in &waiting.notices {
            // Known, so that switching a kind on sends nothing old.
            let is_on = is_on(switches, notice.kind);
            let state = if is_on {
                KeyState::Held { since: now }
            } else {
                KeyState::Known
            };
            for key in &notice.keys {
                let held = self
                    .keys
                    .entry(key.clone())
                    .or_insert_with(|| Key::new(notice, state));
                if !is_on {
                    held.state = KeyState::Known;
                }
            }
        }
    }

    fn state(&self, key: &str) -> Option<KeyState> {
        self.keys.get(key).map(|held| held.state)
    }

    fn held_since(&self, key: &str) -> Option<Instant> {
        match self.state(key)? {
            KeyState::Held { since } => Some(since),
            KeyState::Known | KeyState::HandedOut { .. } => None,
        }
    }

    /// The part of `notice` to send now: what has held long enough, with what began while the
    /// first of it was still held.
    fn due_part(&self, notice: &Notice, now: Instant) -> Option<Notice> {
        let first = notice
            .entries
            .iter()
            .filter_map(|entry| self.held_since(&entry.key))
            .min()?;
        let holds_until = first + HOLD;
        if now < holds_until {
            return None;
        }
        notice.with_entries(|key| {
            self.held_since(key)
                .is_some_and(|since| since <= holds_until || since + HOLD <= now)
        })
    }

    fn change(&mut self, notice: &Notice, change: impl Fn(KeyState) -> Option<KeyState>) {
        for key in &notice.keys {
            if let Some(held) = self.keys.get_mut(key)
                && let Some(state) = change(held.state)
            {
                held.state = state;
            }
        }
    }
}

impl Key {
    fn new(notice: &Notice, state: KeyState) -> Self {
        Self {
            sid: notice.sid.clone(),
            state,
        }
    }
}

const fn is_on(switches: Switches, kind: Kind) -> bool {
    match kind {
        Kind::Items | Kind::Blocked | Kind::Error | Kind::WorkingAgain | Kind::Deploy => {
            switches.needs_you
        }
        Kind::Reports => switches.reports,
        Kind::Turn => switches.turn_ended,
    }
}

#[cfg(test)]
mod tests {
    use board_core::notices::{Entry, Subject};
    use board_core::private_directory::PrivateDirectory;

    use super::super::message::tests::browser;
    use super::super::subscriptions::{
        Browser, Endpoint, NewSubscription, SubscriptionStore, SwitchChange,
    };
    use super::*;

    fn devices(count: usize) -> Vec<Subscription> {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = SubscriptionStore::open(PrivateDirectory::new(root.path().join("private")))
            .expect("opened");
        for number in 0..count {
            let new = NewSubscription {
                endpoint: Endpoint::parse(&format!("https://web.push.apple.com/{number}"))
                    .expect("endpoint"),
                keys: browser().1,
                switches: SwitchChange::default(),
                origin: "https://mypc.tail1234.ts.net".to_owned(),
                browser: Browser::Safari,
            };
            store.store(new, Timestamp::UNIX_EPOCH).expect("stored");
        }
        store.list()
    }

    fn items(ids: &[&str]) -> Waiting {
        let entries: Vec<Entry> = ids
            .iter()
            .map(|id| Entry {
                key: format!("work/{id}"),
                id: (*id).to_owned(),
                of: Subject::Decision,
                detail: Some((*id).to_owned()),
                waiting: None,
            })
            .collect();
        Waiting {
            notices: vec![Notice {
                sid: "work".to_owned(),
                title: "Fix the build".to_owned(),
                kind: Kind::Items,
                keys: entries.iter().map(|entry| entry.key.clone()).collect(),
                entries,
            }],
            unknown: HashSet::new(),
        }
    }

    fn receivers(due: &[Due]) -> Vec<&SubscriptionId> {
        due.iter().map(|due| &due.device).collect()
    }

    /// The decisions for `devices` when the items of `ids` began at `start`.
    fn begun(devices: &[Subscription], ids: &[&str], start: Instant) -> Decisions {
        let mut decisions = Decisions::default();
        decisions.observe(devices, Waiting::default(), start);
        decisions.observe(devices, items(ids), start);
        decisions
    }

    #[test]
    fn a_device_shown_a_notice_is_not_sent_it_then_or_later() {
        let devices = devices(2);
        let start = Instant::now();
        let mut decisions = begun(&devices, &["a"], start);

        decisions.mark_shown(&devices[0].id, &items(&["a"]).notices);

        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(receivers(&due), [&devices[1].id]);
        decisions.observe(&devices, items(&["a"]), start + HOLD);
        assert_eq!(decisions.take_due(true, start + HOLD * 3), []);
    }

    #[test]
    fn of_a_notice_shown_in_part_only_the_rest_is_sent() {
        let devices = devices(1);
        let start = Instant::now();
        let mut decisions = begun(&devices, &["a", "b"], start);

        decisions.mark_shown(&devices[0].id, &items(&["a"]).notices);

        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].notice.keys, ["work/b"]);
    }

    #[test]
    fn a_notice_shown_between_two_tries_is_not_tried_again() {
        let devices = devices(1);
        let start = Instant::now();
        let mut decisions = begun(&devices, &["a"], start);
        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(due.len(), 1);
        assert!(decisions.still_waiting(&due[0]).is_some());

        decisions.mark_shown(&devices[0].id, &items(&["a"]).notices);

        assert_eq!(decisions.still_waiting(&due[0]), None);
        decisions.take_back(&due[0]);
        assert_eq!(decisions.take_due(true, start + HOLD * 3), []);
    }

    #[test]
    fn a_notice_shown_before_it_was_observed_is_not_sent() {
        let devices = devices(1);
        let start = Instant::now();
        let mut decisions = begun(&devices, &[], start);

        decisions.mark_shown(&devices[0].id, &items(&["a"]).notices);
        decisions.observe(&devices, items(&["a"]), start);

        assert_eq!(decisions.take_due(true, start + HOLD), []);
    }

    #[test]
    fn a_shown_notice_that_ended_is_sent_when_it_begins_again() {
        let devices = devices(1);
        let start = Instant::now();
        let mut decisions = begun(&devices, &["a"], start);
        decisions.mark_shown(&devices[0].id, &items(&["a"]).notices);

        decisions.observe(&devices, Waiting::default(), start);
        decisions.observe(&devices, items(&["a"]), start);

        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(receivers(&due), [&devices[0].id]);
    }

    #[test]
    fn a_notice_shown_on_an_unknown_device_is_still_sent_to_the_known_ones() {
        let known = devices(1);
        let unknown = devices(1);
        let start = Instant::now();
        let mut decisions = begun(&known, &["a"], start);

        decisions.mark_shown(&unknown[0].id, &items(&["a"]).notices);

        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(receivers(&due), [&known[0].id]);
    }

    #[test]
    fn a_session_whose_board_cannot_be_read_for_a_while_is_not_new_after_it() {
        let devices = devices(1);
        let start = Instant::now();
        let mut decisions = Decisions::default();
        decisions.observe(&devices, items(&["a"]), start);

        let unreadable = Waiting {
            notices: Vec::new(),
            unknown: HashSet::from(["work".to_owned()]),
        };
        decisions.observe(&devices, unreadable, start);
        decisions.observe(&devices, items(&["a"]), start);

        assert_eq!(decisions.take_due(true, start + HOLD), []);
    }

    #[test]
    fn a_kind_that_is_switched_on_sends_nothing_that_waited_before() {
        let mut devices = devices(1);
        let start = Instant::now();
        let mut decisions = Decisions::default();
        devices[0].switches.needs_you = false;
        decisions.observe(&devices, Waiting::default(), start);
        decisions.observe(&devices, items(&["a"]), start);

        devices[0].switches.needs_you = true;
        decisions.observe(&devices, items(&["a", "b"]), start);

        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].notice.keys, ["work/b"]);
    }

    #[test]
    fn a_report_is_sent_to_the_devices_with_reports_on_whatever_else_they_have_on() {
        let mut devices = devices(2);
        devices[0].switches.needs_you = false;
        devices[1].switches.reports = false;
        let start = Instant::now();
        let mut reports = items(&["a"]);
        reports.notices[0].kind = Kind::Reports;
        let mut decisions = Decisions::default();
        decisions.observe(&devices, Waiting::default(), start);

        decisions.observe(&devices, reports, start);

        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(receivers(&due), [&devices[0].id]);
    }

    #[test]
    fn a_stop_on_an_error_is_sent_to_the_devices_that_have_what_needs_the_user_on() {
        let mut devices = devices(2);
        devices[0].switches.needs_you = true;
        devices[0].switches.turn_ended = false;
        devices[1].switches.needs_you = false;
        devices[1].switches.turn_ended = true;
        let start = Instant::now();
        let stop = || {
            let mut stop = items(&["a"]);
            stop.notices[0].kind = Kind::Error;
            stop
        };
        let mut decisions = Decisions::default();
        decisions.observe(&devices, Waiting::default(), start);

        decisions.observe(&devices, stop(), start);

        assert_eq!(decisions.take_due(true, start + HOLD / 2), []);
        let due = decisions.take_due(true, start + HOLD);
        assert_eq!(receivers(&due), [&devices[0].id]);
        decisions.observe(&devices, stop(), start + HOLD);
        assert_eq!(decisions.take_due(true, start + HOLD * 3), []);
    }

    #[test]
    fn a_stop_on_an_error_that_is_over_within_the_hold_is_not_sent() {
        let devices = devices(1);
        let start = Instant::now();
        let mut stop = items(&["a"]);
        stop.notices[0].kind = Kind::Error;
        let mut decisions = Decisions::default();
        decisions.observe(&devices, Waiting::default(), start);
        decisions.observe(&devices, stop, start);

        decisions.observe(&devices, Waiting::default(), start + HOLD / 2);

        assert_eq!(decisions.take_due(true, start + HOLD), []);
    }
}
