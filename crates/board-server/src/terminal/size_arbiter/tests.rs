use std::collections::BTreeSet;

use super::super::recorded_sizes::{self, Done, Event, Frame, Recorded, Request, What};
use super::*;

const LIMIT: Duration = Duration::from_secs(3);

/// The arbiter gives the same answers to the same events as the one that is simulated. At the end
/// every request has its answer, and none is waited for or still to be made.
#[test]
fn every_recorded_session_gets_what_the_simulated_arbiter_did() {
    let sessions = recorded_sizes::sessions();
    assert!(!sessions.is_empty());
    for session in sessions {
        replay(&session);
    }
}

fn replay(session: &Recorded) {
    let start = Instant::now();
    let mut arbiter = SizeArbiter::default();
    let mut known = BTreeSet::new();
    for (index, entry) in session.relays.iter().enumerate() {
        let context = format!("{:?}, event {index}: {:?}", session.name, entry.event);
        let Some(relay) = entry.event.relay() else {
            arbiter = SizeArbiter::default();
            known.clear();
            continue;
        };
        if known.insert(relay) {
            arbiter.add(relay, LIMIT);
        }
        let time = |at: u64| start + Duration::from_millis(at);
        let effects = match &entry.event {
            Event::Read { at, frame, .. } => {
                assert_not_overdue(&arbiter, relay, time(*at), &context);
                host_frame(*frame).map_or_default(|frame| arbiter.received(relay, frame, time(*at)))
            }
            Event::Asked { at, asked, .. } => {
                assert_not_overdue(&arbiter, relay, time(*at), &context);
                let wish = SizeWish {
                    want: asked.want,
                    seq: asked.seq,
                    room: asked.room,
                };
                arbiter.asked(relay, wish, time(*at))
            }
            Event::Written { at, number, .. } => {
                assert_not_overdue(&arbiter, relay, time(*at), &context);
                arbiter.written(relay, *number, time(*at))
            }
            Event::Limit { at, .. } => {
                assert_eq!(arbiter.limit(relay), Some(time(*at)), "{context}");
                arbiter.limit_reached(relay, time(*at))
            }
            Event::Left { .. } => arbiter.left(relay),
            Event::PageGone { .. } => {
                arbiter.page_gone(relay);
                Vec::new()
            }
            Event::Closed { .. } => arbiter.remove(relay),
            Event::PassedOn { .. } | Event::Restarted => Vec::new(),
        };
        assert_eq!(done(relay, effects), entry.does, "{context}");
    }
    for (id, relay) in &arbiter.relays {
        let context = format!("{:?}, relay {id} at the end: {relay:?}", session.name);
        assert_eq!(relay.unanswered(), None, "{context}");
        assert!(!relay.is_waiting(), "{context}");
        assert!(
            relay.wish.as_ref().is_none_or(|wish| !wish.take),
            "{context}"
        );
    }
}

fn assert_not_overdue(arbiter: &SizeArbiter, relay: RelayId, now: Instant, context: &str) {
    assert!(
        arbiter.limit(relay).is_none_or(|limit| limit >= now),
        "the limit passed before {context}"
    );
}

const fn host_frame(frame: Frame) -> Option<HostFrame> {
    Some(match frame {
        Frame::Info { shell, .. } => HostFrame::Info { shell },
        Frame::Resync => HostFrame::Resync,
        Frame::Size(size) => HostFrame::Size(size),
        Frame::Snapshot => return None,
        Frame::Responder { is } => HostFrame::Responder(is),
        Frame::Handled { number } => HostFrame::Handled(number),
    })
}

/// `effects` of an event of `relay`, as the recording has them.
fn done(relay: RelayId, effects: Vec<Effect>) -> Vec<Done> {
    let mut done = Vec::new();
    let mut add = |relay, what| done.push(Done { relay, what });
    for effect in effects {
        match effect {
            Effect::Ask(ask) => {
                if let Some(number) = ask.probe {
                    add(relay, What::Request(Request::Confirm { number }));
                }
                let number = ask.confirmation;
                let request = match ask.request {
                    SizeRequest::Take(size) => Request::Take { number, size },
                    SizeRequest::Release => unreachable!("the arbiter asks for no release"),
                };
                add(relay, What::Request(request));
                if let Some(number) = number {
                    add(relay, What::Request(Request::Confirm { number }));
                }
            }
            Effect::Withdraw => add(relay, What::Withdraw(true)),
            Effect::Tell { relay, fact } => add(relay, What::Show(fact)),
        }
    }
    done
}

const OLD: Size = Size { cols: 80, rows: 24 };
const ROOM: Size = Size {
    cols: 120,
    rows: 40,
};
const OTHER: Size = Size {
    cols: 100,
    rows: 30,
};

/// An arbiter whose time stands still unless a test moves it.
struct Arbiter {
    arbiter: SizeArbiter,
    now: Instant,
}

impl Arbiter {
    /// With `relays` page connections, all caught up while nobody has the size.
    fn of(relays: u64, shell: bool) -> Self {
        let mut this = Self {
            arbiter: SizeArbiter::default(),
            now: Instant::now(),
        };
        for id in 1..=relays {
            this.arbiter.add(id, LIMIT);
            this.read(id, HostFrame::Info { shell });
            this.catch_up(id, OLD, false);
        }
        this
    }

    fn read(&mut self, id: RelayId, frame: HostFrame) -> Vec<Effect> {
        self.arbiter.received(id, frame, self.now)
    }

    fn written(&mut self, id: RelayId, number: u64) -> Vec<Effect> {
        self.arbiter.written(id, number, self.now)
    }

    fn catch_up(&mut self, id: RelayId, size: Size, responder: bool) -> Vec<Effect> {
        self.read(id, HostFrame::Size(size));
        self.read(id, HostFrame::Responder(responder))
    }

    fn wants(&mut self, id: RelayId, want: Want, seq: u64, room: Size) -> Vec<Effect> {
        self.arbiter
            .asked(id, SizeWish { want, seq, room }, self.now)
    }

    /// Lets the limit of the relay pass.
    fn wait(&mut self, id: RelayId) -> Vec<Effect> {
        self.now = self.arbiter.limit(id).unwrap();
        self.arbiter.limit_reached(id, self.now)
    }
}

/// What `effects` ask the session host for.
fn asks(effects: &[Effect]) -> Vec<SizeRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Ask(ask) => Some(ask.request),
            _ => None,
        })
        .collect()
}

/// What `effects` tell the page of `id`: who has the size, which it is, which request is answered
/// and how.
fn told(id: RelayId, effects: &[Effect]) -> Vec<(SizeOwner, Size, u64, SizeOutcome)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Tell { relay, fact } if *relay == id => {
                let size = Size {
                    cols: fact.cols,
                    rows: fact.rows,
                };
                Some((fact.owner, size, fact.answered, fact.outcome))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_page_that_became_the_owner_by_typing_gets_the_size_of_its_room() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Keep, 1, ROOM);

    let typed = arbiter.read(1, HostFrame::Responder(true));

    assert_eq!(asks(&typed), [SizeRequest::Take(ROOM)]);
}

#[test]
fn a_page_not_in_use_that_became_the_owner_by_typing_owns_the_size_as_it_is() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Release, 1, ROOM);

    let typed = arbiter.read(1, HostFrame::Responder(true));

    assert_eq!(asks(&typed), []);
    assert_eq!(
        told(1, &typed),
        [(SizeOwner::You, OLD, 1, SizeOutcome::Refused)]
    );
}

#[test]
fn a_page_that_gives_the_size_up_is_told_whether_it_still_owns_it_and_nothing_is_asked_for() {
    for (owns, answer) in [
        (false, (SizeOwner::None, OLD, 1, SizeOutcome::Applied)),
        (true, (SizeOwner::You, OLD, 1, SizeOutcome::Refused)),
    ] {
        let mut arbiter = Arbiter::of(1, true);
        arbiter.read(1, HostFrame::Responder(owns));

        let given_up = arbiter.wants(1, Want::Release, 1, ROOM);

        assert_eq!(asks(&given_up), []);
        assert_eq!(told(1, &given_up), [answer]);
    }
}

#[test]
fn giving_the_size_up_is_answered_once_no_request_is_under_way_and_drops_a_take_still_to_be_made() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.wants(1, Want::Take, 2, OTHER);

    let given_up = arbiter.wants(1, Want::Release, 3, OTHER);
    arbiter.read(1, HostFrame::Responder(true));
    let taken = arbiter.read(1, HostFrame::Size(ROOM));
    let confirmed = arbiter.read(1, HostFrame::Handled(1));

    assert_eq!(given_up, []);
    assert_eq!(
        told(1, &taken),
        [(SizeOwner::You, ROOM, 0, SizeOutcome::Refused)]
    );
    assert_eq!(asks(&confirmed), []);
    assert_eq!(
        told(1, &confirmed),
        [(SizeOwner::You, ROOM, 3, SizeOutcome::Refused)]
    );
}

#[test]
fn giving_the_size_up_behind_a_request_without_an_answer_gets_its_outcome_after_the_limit() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.read(1, HostFrame::Responder(true));
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.wants(1, Want::Release, 2, ROOM);

    let at_the_limit = arbiter.wait(1);
    arbiter.read(1, HostFrame::Size(ROOM));
    let confirmed = arbiter.read(1, HostFrame::Handled(1));

    assert_eq!(
        told(1, &at_the_limit),
        [(SizeOwner::You, OLD, 2, SizeOutcome::NotYet)]
    );
    assert_eq!(
        told(1, &confirmed),
        [(SizeOwner::You, ROOM, 2, SizeOutcome::Refused)]
    );
}

#[test]
fn a_page_that_went_asks_for_nothing_and_waits_for_nothing() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.wants(1, Want::Take, 2, OTHER);

    arbiter.arbiter.page_gone(1);

    assert_eq!(arbiter.arbiter.limit(1), None);
    let later = [
        arbiter.read(1, HostFrame::Responder(true)),
        arbiter.read(1, HostFrame::Size(ROOM)),
        arbiter.read(1, HostFrame::Handled(1)),
    ];
    for effects in later {
        assert_eq!(asks(&effects), []);
    }
}

#[test]
fn a_confirmation_read_before_the_screen_is_sent_again_waits_for_the_size_in_it() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Take, 1, ROOM);

    arbiter.read(1, HostFrame::Resync);
    let confirmed = arbiter.read(1, HostFrame::Handled(1));
    let caught_up = arbiter.catch_up(1, ROOM, true);

    assert_eq!(told(1, &confirmed), []);
    assert_eq!(asks(&caught_up), []);
    assert_eq!(
        told(1, &caught_up).last(),
        Some(&(SizeOwner::You, ROOM, 1, SizeOutcome::Applied))
    );
}

#[test]
fn a_confirmation_read_before_a_screen_without_the_size_ends_the_request_as_refused() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Take, 1, ROOM);

    arbiter.read(1, HostFrame::Resync);
    arbiter.read(1, HostFrame::Handled(1));
    let caught_up = arbiter.catch_up(1, OLD, false);
    let next = arbiter.wants(1, Want::Take, 2, ROOM);

    assert_eq!(
        told(1, &caught_up).last(),
        Some(&(SizeOwner::None, OLD, 1, SizeOutcome::Refused))
    );
    assert_eq!(asks(&next), [SizeRequest::Take(ROOM)]);
}

#[test]
fn the_late_word_that_a_page_lost_the_size_does_not_take_it_from_the_new_owner() {
    let mut arbiter = Arbiter::of(2, true);
    arbiter.read(1, HostFrame::Responder(true));
    arbiter.wants(2, Want::Take, 1, ROOM);
    arbiter.read(2, HostFrame::Responder(true));
    let taken = arbiter.read(2, HostFrame::Size(ROOM));

    let late = arbiter.read(1, HostFrame::Responder(false));

    assert_eq!(
        told(1, &taken),
        [(SizeOwner::Page, ROOM, 0, SizeOutcome::Refused)]
    );
    assert_eq!(late, []);
}

#[test]
fn a_take_that_was_seen_is_answered_by_a_session_host_that_never_confirmed_anything() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.wants(1, Want::Take, 1, ROOM);
    let written = arbiter.written(1, 2);

    arbiter.read(1, HostFrame::Responder(true));
    let taken = arbiter.read(1, HostFrame::Size(ROOM));

    assert_eq!(written, []);
    assert_eq!(
        told(1, &taken).last(),
        Some(&(SizeOwner::You, ROOM, 1, SizeOutcome::Applied))
    );
}

#[test]
fn a_take_that_is_so_before_it_was_written_is_answered_once_it_was() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.wants(1, Want::Take, 1, ROOM);

    arbiter.read(1, HostFrame::Responder(true));
    let so = arbiter.read(1, HostFrame::Size(ROOM));
    let another = arbiter.written(1, 1);
    let written = arbiter.written(1, 2);

    assert!(
        told(1, &so)
            .iter()
            .all(|(_, _, answered, _)| *answered == 0)
    );
    assert_eq!(another, []);
    assert_eq!(
        told(1, &written),
        [(SizeOwner::You, ROOM, 1, SizeOutcome::Applied)]
    );
}

#[test]
fn a_take_that_was_so_but_never_written_is_asked_again_on_the_next_connection() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.read(1, HostFrame::Responder(true));
    arbiter.read(1, HostFrame::Size(ROOM));

    arbiter.arbiter.left(1);
    arbiter.read(1, HostFrame::Info { shell: false });
    let caught_up = arbiter.catch_up(1, ROOM, false);

    assert_eq!(asks(&caught_up), [SizeRequest::Take(ROOM)]);
}

#[test]
fn a_take_not_written_at_the_limit_outlives_a_later_request_and_the_connection() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.wait(1);

    let kept = arbiter.wants(1, Want::Keep, 2, OTHER);
    arbiter.arbiter.left(1);
    arbiter.read(1, HostFrame::Info { shell: false });
    let caught_up = arbiter.catch_up(1, OLD, false);

    assert_eq!(
        told(1, &kept),
        [(SizeOwner::None, OLD, 2, SizeOutcome::NotYet)]
    );
    assert_eq!(asks(&caught_up), [SizeRequest::Take(OTHER)]);
}

#[test]
fn an_owner_that_is_only_told_it_is_none_any_more_leaves_the_size_to_nobody_known() {
    let mut arbiter = Arbiter::of(2, true);
    arbiter.read(1, HostFrame::Responder(true));

    let lost = arbiter.read(1, HostFrame::Responder(false));

    for page in [1, 2] {
        assert!(matches!(
            told(page, &lost)[..],
            [(SizeOwner::None, OLD, 0, _)]
        ));
    }
}

#[test]
fn a_size_that_a_desktop_terminal_gives_the_session_is_told_to_every_page() {
    let mut arbiter = Arbiter::of(2, true);

    let resized = arbiter.read(1, HostFrame::Size(OTHER));

    for page in [1, 2] {
        assert!(matches!(
            told(page, &resized)[..],
            [(SizeOwner::None, OTHER, 0, _)]
        ));
    }
}

#[test]
fn a_page_that_comes_back_after_a_restart_of_the_server_is_told_and_answered_anew() {
    let mut before = Arbiter::of(1, true);
    before.wants(1, Want::Take, 7, ROOM);

    let mut after = Arbiter::of(0, true);
    after.arbiter.add(1, LIMIT);
    after.read(1, HostFrame::Info { shell: true });
    let first = after.catch_up(1, ROOM, false);
    let asked = after.wants(1, Want::Take, 1, ROOM);

    assert!(matches!(
        told(1, &first)[..],
        [(SizeOwner::None, ROOM, 0, _)]
    ));
    assert_eq!(asks(&asked), [SizeRequest::Take(ROOM)]);
}

#[test]
fn a_confirmation_after_the_limit_brings_the_outcome_that_was_not_known_before() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Take, 1, ROOM);

    let at_the_limit = arbiter.wait(1);
    arbiter.read(1, HostFrame::Responder(true));
    arbiter.read(1, HostFrame::Size(ROOM));
    arbiter.read(1, HostFrame::Responder(false));
    let confirmed = arbiter.read(1, HostFrame::Handled(1));

    assert_eq!(
        told(1, &at_the_limit),
        [(SizeOwner::None, OLD, 1, SizeOutcome::NotYet)]
    );
    assert_eq!(
        told(1, &confirmed),
        [(SizeOwner::None, ROOM, 1, SizeOutcome::Refused)]
    );
}

#[test]
fn a_request_done_after_the_limit_gets_its_outcome_before_the_session_host_is_known_to_confirm() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.written(1, 2);

    let at_the_limit = arbiter.wait(1);
    arbiter.read(1, HostFrame::Handled(1));
    arbiter.read(1, HostFrame::Responder(true));
    let taken = arbiter.read(1, HostFrame::Size(ROOM));
    arbiter.read(1, HostFrame::Handled(2));
    let lost = arbiter.read(1, HostFrame::Responder(false));

    assert_eq!(
        told(1, &at_the_limit),
        [(SizeOwner::None, OLD, 1, SizeOutcome::NotYet)]
    );
    assert_eq!(
        told(1, &taken).last(),
        Some(&(SizeOwner::You, ROOM, 1, SizeOutcome::Applied))
    );
    assert_eq!(
        told(1, &lost),
        [(SizeOwner::None, ROOM, 1, SizeOutcome::Refused)]
    );
}

#[test]
fn a_size_the_page_has_already_is_an_outcome_at_the_limit_without_a_confirmation() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.catch_up(1, ROOM, true);
    let asked = arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.written(1, 2);

    let at_the_limit = arbiter.wait(1);
    let lost = arbiter.read(1, HostFrame::Responder(false));

    assert_eq!(asks(&asked), [SizeRequest::Take(ROOM)]);
    assert_eq!(
        told(1, &at_the_limit),
        [(SizeOwner::You, ROOM, 1, SizeOutcome::Applied)]
    );
    assert_eq!(
        told(1, &lost),
        [(SizeOwner::None, ROOM, 1, SizeOutcome::Refused)]
    );
}

#[test]
fn a_size_the_page_has_already_is_no_outcome_at_the_limit_of_a_take_that_was_not_written() {
    for confirms in [true, false] {
        let mut arbiter = Arbiter::of(1, confirms);
        arbiter.catch_up(1, ROOM, true);
        arbiter.wants(1, Want::Take, 1, ROOM);
        let number = arbiter.arbiter.relays[&1].last_number;

        let at_the_limit = arbiter.wait(1);
        let mut written = arbiter.written(1, number);
        if confirms {
            written.extend(arbiter.read(1, HostFrame::Handled(number)));
        }

        assert_eq!(
            told(1, &at_the_limit),
            [(SizeOwner::You, ROOM, 1, SizeOutcome::NotYet)],
            "confirms: {confirms}"
        );
        assert_eq!(
            told(1, &written),
            [(SizeOwner::You, ROOM, 1, SizeOutcome::Applied)],
            "confirms: {confirms}"
        );
    }
}

#[test]
fn a_second_take_of_a_size_the_page_has_is_answered_as_not_yet_until_it_is_written_too() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.catch_up(1, ROOM, true);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.written(1, 2);
    arbiter.wants(1, Want::Take, 2, ROOM);

    let at_the_limit = arbiter.wait(1);
    arbiter.written(1, 3);
    let at_the_next = arbiter.wait(1);

    assert_eq!(asks(&at_the_limit), [SizeRequest::Take(ROOM)]);
    assert_eq!(
        told(1, &at_the_limit),
        [(SizeOwner::You, ROOM, 2, SizeOutcome::NotYet)]
    );
    assert_eq!(
        told(1, &at_the_next),
        [(SizeOwner::You, ROOM, 2, SizeOutcome::Applied)]
    );
}

#[test]
fn a_confirmation_ends_a_request_for_what_was_so_but_is_not_any_more() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.catch_up(1, ROOM, true);
    arbiter.wants(1, Want::Take, 1, OTHER);
    arbiter.read(1, HostFrame::Resync);
    arbiter.catch_up(1, ROOM, true);
    arbiter.wants(1, Want::Take, 2, ROOM);
    let unknown = arbiter.read(1, HostFrame::Handled(1));
    arbiter.read(1, HostFrame::Responder(false));

    let confirmed = arbiter.read(1, HostFrame::Handled(2));
    let later = arbiter.wants(1, Want::Take, 3, OTHER);

    assert_eq!(asks(&unknown), [SizeRequest::Take(ROOM)]);
    assert_eq!(
        told(1, &confirmed),
        [(SizeOwner::None, ROOM, 2, SizeOutcome::Refused)]
    );
    assert_eq!(asks(&later), [SizeRequest::Take(OTHER)]);
}

#[test]
fn a_later_request_does_not_put_off_the_answer() {
    let mut arbiter = Arbiter::of(1, true);
    let start = arbiter.now;
    arbiter.wants(1, Want::Take, 1, ROOM);

    arbiter.now += LIMIT / 2;
    arbiter.wants(1, Want::Take, 2, OTHER);

    assert_eq!(arbiter.arbiter.limit(1), Some(start + LIMIT));
}

#[test]
fn a_page_connection_that_is_removed_is_not_the_owner_any_more() {
    let mut arbiter = Arbiter::of(2, true);
    arbiter.read(1, HostFrame::Responder(true));

    let removed = arbiter.arbiter.remove(1);

    assert_eq!(told(1, &removed), []);
    assert!(matches!(
        told(2, &removed)[..],
        [(SizeOwner::None, OLD, 0, _)]
    ));
}

#[test]
fn a_request_sent_at_the_limit_to_a_session_host_that_never_confirms_has_a_limit_of_its_own() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.wants(1, Want::Take, 2, OTHER);

    let at_the_limit = arbiter.wait(1);

    assert_eq!(asks(&at_the_limit), [SizeRequest::Take(OTHER)]);
    assert_eq!(arbiter.arbiter.limit(1), Some(arbiter.now + LIMIT));
    arbiter.wait(1);
    let next = arbiter.wants(1, Want::Take, 3, ROOM);
    assert_eq!(asks(&next), [SizeRequest::Take(ROOM)]);
}

#[test]
fn a_take_followed_by_a_keep_is_asked_again_after_a_lost_connection() {
    let mut arbiter = Arbiter::of(1, true);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.wants(1, Want::Keep, 2, OTHER);

    arbiter.arbiter.left(1);
    arbiter.read(1, HostFrame::Info { shell: true });
    let caught_up = arbiter.catch_up(1, OLD, false);

    assert_eq!(asks(&caught_up), [SizeRequest::Take(OTHER)]);
}

#[test]
fn a_request_still_to_be_made_at_the_limit_is_answered_as_not_yet() {
    let mut arbiter = Arbiter::of(1, false);
    arbiter.catch_up(1, ROOM, true);
    arbiter.wants(1, Want::Take, 1, ROOM);
    arbiter.wants(1, Want::Take, 2, OTHER);

    let at_the_limit = arbiter.wait(1);

    assert_eq!(
        told(1, &at_the_limit),
        [(SizeOwner::You, ROOM, 2, SizeOutcome::NotYet)]
    );
}
