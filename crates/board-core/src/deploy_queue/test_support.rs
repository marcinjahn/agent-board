use std::collections::BTreeSet;

use jiff::Timestamp;

use super::{DeployQueue, DeployRequest, Facts, HubFacts, Standing};

pub(crate) const PULL: &str = "https://github.com/example-org/shop/pull/42";
pub(crate) const OTHER_PULL: &str = "https://github.com/example-org/depot/pull/7";
pub(crate) const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";
pub(crate) const ID: &str = "deploy-example-org-shop-42";
pub(crate) const HUB: &str = "hub-session";

pub(crate) const RUNNING: HubFacts<'_> = facts_of(Standing::Running);
pub(crate) const PAUSED: HubFacts<'_> = facts_of(Standing::Paused);
pub(crate) const ENDED: HubFacts<'_> = facts_of(Standing::Ended);

const fn facts_of(standing: Standing) -> HubFacts<'static> {
    HubFacts {
        standing,
        shown: super::ShownSession {
            title: None,
            location: None,
        },
        starting: false,
        declared: None,
        failure: None,
        missing: None,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Hub {
    ReadsNotes,
    IgnoresNotes,
}

pub(crate) fn at(second: i64) -> Timestamp {
    Timestamp::new(1_900_000_000 + second, 0).unwrap()
}

pub(crate) fn owners() -> BTreeSet<String> {
    BTreeSet::from(["example-org".to_owned()])
}

pub(crate) fn accept(queue: &mut DeployQueue, sid: &str, hub: Hub, when: Timestamp) {
    let declared = queue.declare(sid, matches!(hub, Hub::ReadsNotes), when);
    assert!(declared.changed);
    assert!(queue.accept(sid, when).unwrap().changed);
}

/// An empty queue with an accepted hub that declared itself.
pub(crate) fn queue_with_hub(hub: Hub) -> DeployQueue {
    let mut queue = DeployQueue::default();
    accept(&mut queue, HUB, hub, at(0));
    queue
}

/// Requests a deployment and returns its id.
pub(crate) fn request(
    queue: &mut DeployQueue,
    url: &str,
    note: Option<&str>,
    when: Timestamp,
) -> String {
    let request = DeployRequest {
        url: Some(url),
        note,
        ..DeployRequest::default()
    };
    queue.request(&request, &owners(), when).unwrap().value.id
}

/// Types everything that is due into the hub, with references from `first` on, and returns the
/// messages.
pub(crate) fn send_all(queue: &mut DeployQueue, first: i64, when: Timestamp) -> Vec<String> {
    let mut messages = Vec::new();
    for (reference, line) in (first..).zip(queue.due(&RUNNING)) {
        let reference = line.reference.unwrap_or(reference);
        assert!(queue.record_sent(&line, reference, when).changed);
        messages.push(line.message(HUB, reference));
    }
    messages
}

pub(crate) fn facts<'a>(
    hub: HubFacts<'a>,
    owners: &'a BTreeSet<String>,
    now: Timestamp,
) -> Facts<'a> {
    Facts {
        hub,
        owners,
        offers: &[],
        open_questions: &[],
        now,
    }
}
