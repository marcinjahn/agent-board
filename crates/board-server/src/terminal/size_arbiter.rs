//! Who has the size of one session's terminal, and what each page's request about it came to.
//!
//! Each page says what it wants and is told what is so. For each page connection the session host
//! is asked to give the page the size, one request at a time, each followed by a request to confirm
//! it, and only for what is not so already. The outcome goes by what the session host sends back
//! once the request was written. A page that gives the size up is only answered: the size stays as
//! it is until another viewer takes it.
//!
//! This is the rule alone: it is given what was read and what time it is, and says what to do.
//! `web/tests/unit/terminal-size-arbiter.ts` has the same rule, on which it is simulated with
//! everything that can cross on the way. The two are compared by the sessions recorded there.

use std::collections::BTreeMap;
use std::time::Duration;

use board_session_host::Size;
use tokio::time::Instant;

use super::frames::{SizeFact, SizeOutcome, SizeOwner, Want};
use super::outbox::{SizeAsk, SizeRequest};

/// The number of a page connection. A newer one has a higher number.
pub(super) type RelayId = u64;

/// What a page asks for about the size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SizeWish {
    pub want: Want,
    /// The number of the request among those of its page connection, from 1.
    pub seq: u64,
    /// The size the page's terminal fits.
    pub room: Size,
}

/// What was read on a connection to the session host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HostFrame {
    /// The first message of a new connection.
    Info {
        shell: bool,
    },
    /// Everything is sent again.
    Resync,
    Size(Size),
    Responder(bool),
    /// The reply to the request to confirm that has this number.
    Handled(u64),
}

/// What is to be done, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// The session host is to be asked for this on the connection of the relay the event was of,
    /// instead of what was not written there yet.
    Ask(SizeAsk),
    /// What was not written yet on that connection is no longer to be asked for.
    Withdraw,
    /// The page of `relay` is to be told this.
    Tell { relay: RelayId, fact: SizeFact },
}

/// The arbiter of one session, shared by the relays of its pages.
///
/// Each relay reads its own connection, and nothing orders what two of them read. So the owner is
/// the last relay told that it is, among those not told otherwise since, and the size is the one
/// its connection has. While no page owns the size it is the last one read on a connection that is
/// still open: only those are sure to be sent every size.
#[derive(Debug, Default)]
pub(super) struct SizeArbiter {
    generation: u64,
    relays: BTreeMap<RelayId, Relay>,
    owners: Vec<RelayId>,
    /// Those with an open connection, the one that read a size last at the end.
    sized: Vec<RelayId>,
    /// The size of the current generation.
    shown: Option<Size>,
    effects: Vec<Effect>,
}

/// What the arbiter knows about one page connection.
#[derive(Debug)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
struct Relay {
    /// How long a request may stay without an answer.
    answer_limit: Duration,
    responder: bool,
    /// Whether it is the owner now and the size it asked for is still to be read.
    gaining: bool,
    size: Option<Size>,
    catching_up: bool,
    wish: Option<Wish>,
    in_flight: Option<InFlight>,
    /// The number given to a request to confirm last.
    last_number: u64,
    /// Whether the session host is sure to answer a request to confirm: only a shell's always did,
    /// whatever another says about itself, so of those it counts what this connection has shown.
    confirms: bool,
    /// Whether this connection was asked for a confirmation yet.
    probed: bool,
    answered: u64,
    /// Whether the latest answer was given without an outcome.
    late: bool,
    /// Whether it is known what the session host did about the last thing it was asked for.
    done: bool,
    /// Whether the latest request may have been granted by frames that are still to be sent again.
    unsure: bool,
    /// Until when the page has to be answered, or a session host that may never confirm is waited
    /// for.
    limit: Option<Instant>,
}

/// What a page wants, by its latest request.
#[derive(Debug)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
struct Wish {
    active: bool,
    /// Whether it asked to become the owner and has no final answer yet.
    taking: bool,
    /// Whether the session host is still to be asked for that.
    take: bool,
    /// Whether a request for it was written.
    written: bool,
    room: Size,
    seq: u64,
}

/// The request the session host was asked for last.
#[derive(Debug)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
struct InFlight {
    /// The size the page is to be given.
    take: Size,
    confirmation: u64,
    /// Whether it was written: until then, what is read comes from something else.
    written: bool,
    /// Whether the session host was seen to do it.
    seen: bool,
    /// Whether anything read since it was made showed it to be so.
    shown: bool,
    /// Whether it was so already when it was sent, by frames that say nothing for sure because the
    /// outcome of the request before is unknown.
    so_before: bool,
    /// Whether everything was sent again since, perhaps from before the session host did it.
    resent: bool,
    /// Whether it is confirmed while what it did is still to be sent again.
    confirmed: bool,
    /// Whether the limit passed before the session host was known to confirm: the next request
    /// need not wait for this one, whose outcome still counts.
    overdue: bool,
}

impl SizeArbiter {
    /// Adds the page connection `id`, whose requests are answered within `answer_limit`.
    pub(super) fn add(&mut self, id: RelayId, answer_limit: Duration) {
        self.relays.insert(id, Relay::new(answer_limit));
    }

    /// The page asked for something.
    pub(super) fn asked(&mut self, id: RelayId, wish: SizeWish, now: Instant) -> Vec<Effect> {
        if let Some(relay) = self.relays.get_mut(&id) {
            // A later request does not put off the answer that an earlier one waits for.
            if relay.unanswered().is_none() {
                relay.start_limit(now);
            }
            relay.wish = Some(Wish::latest(wish, relay.wish.as_ref()));
            self.pump(id, now);
        }
        self.take_effects()
    }

    /// The relay read `frame` from the session host.
    pub(super) fn received(&mut self, id: RelayId, frame: HostFrame, now: Instant) -> Vec<Effect> {
        if self.relays.contains_key(&id) {
            self.read(id, frame);
            let relay = self.relay(id);
            if !relay.catching_up {
                relay.note_what_is_done();
                self.pump(id, now);
            }
        }
        self.take_effects()
    }

    /// The request whose confirmation has this number was written to the session host.
    pub(super) fn written(&mut self, id: RelayId, number: u64, now: Instant) -> Vec<Effect> {
        if let Some(relay) = self.relays.get_mut(&id)
            && relay.note_written(number)
        {
            self.pump(id, now);
        }
        self.take_effects()
    }

    /// The connection to the session host ended, or was left. The page asks again once it is
    /// caught up on another one.
    pub(super) fn left(&mut self, id: RelayId) -> Vec<Effect> {
        if let Some(relay) = self.relays.get_mut(&id) {
            relay.disconnected();
            self.effects.push(Effect::Withdraw);
            self.no_longer_sized(id);
            self.owns(id, false);
        }
        self.take_effects()
    }

    /// The page went; the connection to the session host may stay for a while.
    pub(super) fn page_gone(&mut self, id: RelayId) {
        if let Some(relay) = self.relays.get_mut(&id) {
            relay.wish = None;
            relay.limit = None;
        }
    }

    /// Forgets the page connection.
    pub(super) fn remove(&mut self, id: RelayId) -> Vec<Effect> {
        if self.relays.contains_key(&id) {
            self.no_longer_sized(id);
            self.owns(id, false);
            self.relays.remove(&id);
            self.effects
                .retain(|effect| !matches!(effect, Effect::Tell { relay, .. } if *relay == id));
        }
        self.take_effects()
    }

    /// When [`limit_reached`](Self::limit_reached) is to be called next.
    pub(super) fn limit(&self, id: RelayId) -> Option<Instant> {
        self.relays.get(&id)?.limit
    }

    /// The limit of the page connection passed.
    pub(super) fn limit_reached(&mut self, id: RelayId, now: Instant) -> Vec<Effect> {
        if let Some(relay) = self.relays.get_mut(&id) {
            relay.limit = None;
            let is_known = relay.is_so_unconfirmed();
            if is_known {
                relay.done = true;
                relay.in_flight = None;
            }
            if let Some(seq) = relay.unanswered() {
                let is_over = is_known && !relay.is_still_to_be_written() && relay.is_granted();
                self.answer(id, seq, !is_over);
            }
            let relay = self.relay(id);
            if !relay.confirms {
                // It may never be confirmed.
                if let Some(in_flight) = &mut relay.in_flight {
                    in_flight.overdue = true;
                }
                self.pump(id, now);
            }
        }
        self.take_effects()
    }

    fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    fn relay(&mut self, id: RelayId) -> &mut Relay {
        match self.relays.get_mut(&id) {
            Some(relay) => relay,
            None => unreachable!("the arbiter does not know page connection {id}"),
        }
    }

    fn read(&mut self, id: RelayId, frame: HostFrame) {
        let relay = self.relay(id);
        match frame {
            HostFrame::Info { shell } => {
                relay.confirms = shell;
                relay.catching_up = true;
            }
            HostFrame::Resync => relay.catching_up = true,
            HostFrame::Size(size) => {
                relay.size = Some(size);
                if std::mem::take(&mut relay.gaining) {
                    self.owns(id, true);
                }
                self.sized.retain(|sized| *sized != id);
                self.sized.push(id);
                self.size_may_have_changed();
            }
            HostFrame::Responder(is) => {
                relay.responder = is;
                // The size follows, at the latest with the request that is under way, so the two
                // are told as one change. Without confirmations that request may never be done.
                relay.gaining =
                    is && relay.confirms && !relay.catching_up && relay.takes_another_size();
                if !relay.gaining {
                    self.owns(id, is);
                }
                if self.relay(id).catching_up {
                    self.caught_up(id);
                }
            }
            HostFrame::Handled(number) => relay.confirmed(number),
        }
    }

    fn caught_up(&mut self, id: RelayId) {
        let relay = self.relay(id);
        relay.catching_up = false;
        match &mut relay.in_flight {
            Some(in_flight) if in_flight.confirmed => {
                relay.done = true;
                relay.in_flight = None;
            }
            Some(in_flight) => in_flight.resent = true,
            None => {}
        }
        self.tell(id);
    }

    /// One request at a time, and only for what is not so already.
    fn pump(&mut self, id: RelayId, now: Instant) {
        let relay = self.relay(id);
        if relay.catching_up || relay.is_waiting() {
            return;
        }
        let Some(wish) = &mut relay.wish else { return };
        let active = wish.active;
        let follows = active && relay.responder && relay.size != Some(wish.room);
        if std::mem::take(&mut wish.take) || follows {
            let room = wish.room;
            let ask = relay.ask(room, now);
            self.effects.push(Effect::Ask(ask));
        } else if let Some(seq) = relay.unanswered() {
            relay.limit = None;
            // The session host is asked for nothing where a page gives the size up, so the outcome
            // of that is always known.
            let late = active && (relay.unsure || relay.is_still_to_be_written());
            self.answer(id, seq, late);
        } else if relay.late && (relay.done || !active) {
            // The answer at the limit is followed by one with the outcome.
            let seq = relay.answered;
            self.answer(id, seq, false);
        }
    }

    fn answer(&mut self, id: RelayId, seq: u64, late: bool) {
        let relay = self.relay(id);
        relay.answered = seq;
        relay.late = late;
        if let Some(wish) = &mut relay.wish
            && !late
        {
            wish.taking = false;
        }
        self.tell(id);
    }

    fn owns(&mut self, id: RelayId, is: bool) {
        let before = self.owners.last().copied();
        if !is {
            self.owners.retain(|owner| *owner != id);
        } else if !self.owners.contains(&id) {
            self.owners.push(id);
        }
        if self.owners.last().copied() != before {
            self.changed();
        }
    }

    fn no_longer_sized(&mut self, id: RelayId) {
        self.sized.retain(|sized| *sized != id);
        self.size_may_have_changed();
    }

    fn size(&self) -> Option<Size> {
        self.owners
            .last()
            .or(self.sized.last())
            .and_then(|id| self.relays.get(id)?.size)
            .or(self.shown)
    }

    fn size_may_have_changed(&mut self) {
        if self.size() != self.shown {
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.generation += 1;
        self.shown = self.size();
        let relays: Vec<RelayId> = self.relays.keys().copied().collect();
        for id in relays {
            self.tell(id);
        }
    }

    /// Tells the page of `id` what is so. Its first fact comes with the end of its first catch-up.
    fn tell(&mut self, id: RelayId) {
        let Some(size) = self.size() else { return };
        let owner = match self.owners.last() {
            Some(owner) if *owner == id => SizeOwner::You,
            Some(_) => SizeOwner::Page,
            None => SizeOwner::None,
        };
        let generation = self.generation;
        let relay = self.relay(id);
        if relay.catching_up && relay.answered == 0 {
            return;
        }
        let fact = SizeFact {
            generation,
            owner,
            cols: size.cols,
            rows: size.rows,
            answered: relay.answered,
            outcome: relay.outcome(),
        };
        self.effects.push(Effect::Tell { relay: id, fact });
    }
}

impl Relay {
    const fn new(answer_limit: Duration) -> Self {
        Self {
            answer_limit,
            responder: false,
            gaining: false,
            size: None,
            catching_up: true,
            wish: None,
            in_flight: None,
            last_number: 0,
            confirms: false,
            probed: false,
            answered: 0,
            late: false,
            done: false,
            unsure: false,
            limit: None,
        }
    }

    /// The number of the page's latest request, unless it is answered.
    fn unanswered(&self) -> Option<u64> {
        let seq = self.wish.as_ref()?.seq;
        (seq != self.answered).then_some(seq)
    }

    fn start_limit(&mut self, now: Instant) {
        self.limit = Some(now + self.answer_limit);
    }

    fn disconnected(&mut self) {
        if let Some(wish) = &mut self.wish {
            // Even a take that was granted is void: the owner went with the connection.
            wish.take |= wish.taking;
            wish.written = false;
        }
        self.in_flight = None;
        self.done = false;
        self.late = true;
        self.confirms = false;
        self.probed = false;
        self.catching_up = true;
        self.responder = false;
        self.gaining = false;
    }

    /// The session host replied to the request to confirm that has this number.
    fn confirmed(&mut self, number: u64) {
        self.confirms = true;
        let Some(in_flight) = &mut self.in_flight else {
            return;
        };
        if in_flight.confirmation > number {
            return;
        }
        if in_flight.seen || in_flight.resent || in_flight.so_before {
            self.unsure = !in_flight.seen && in_flight.resent;
            self.done = !self.unsure;
            self.in_flight = None;
        } else {
            in_flight.confirmed = true;
        }
    }

    fn note_what_is_done(&mut self) {
        let Some(in_flight) = &self.in_flight else {
            return;
        };
        if !self.is_done(in_flight.take) {
            return;
        }
        let is_over = if self.confirms {
            in_flight.confirmed
        } else {
            in_flight.written
        };
        if is_over {
            self.done = true;
            self.in_flight = None;
        } else if let Some(in_flight) = &mut self.in_flight {
            in_flight.seen = true;
            in_flight.shown = true;
        }
    }

    /// The request whose confirmation has this number was written. Returns whether that ends it:
    /// where nothing is sure to be confirmed, nothing more may come that says it was done.
    fn note_written(&mut self, number: u64) -> bool {
        let Some(in_flight) = &mut self.in_flight else {
            return false;
        };
        if in_flight.confirmation != number {
            return false;
        }
        in_flight.written = true;
        if let Some(wish) = &mut self.wish
            && !wish.take
            && wish.room == in_flight.take
        {
            wish.written = true;
        }
        let is_known = in_flight.shown || in_flight.overdue;
        if !is_known || !self.is_so_unconfirmed() {
            return false;
        }
        self.done = true;
        self.in_flight = None;
        true
    }

    /// Makes a take of `take` the request that is under way.
    fn ask(&mut self, take: Size, now: Instant) -> SizeAsk {
        // Answered before anything the request does is read, so it shows in time whether this
        // session host confirms.
        let probe = (!self.confirms && !self.probed).then(|| self.next_number());
        self.probed = true;
        let confirmation = self.next_number();
        let is_so = self.is_done(take);
        self.in_flight = Some(InFlight {
            take,
            confirmation,
            written: false,
            // What the previous request left unknown says nothing about this one.
            seen: is_so && !self.unsure,
            shown: false,
            so_before: is_so && self.unsure,
            resent: false,
            confirmed: false,
            overdue: false,
        });
        self.unsure = false;
        self.done = false;
        if self.limit.is_none() && !self.confirms {
            self.start_limit(now);
        }
        SizeAsk {
            request: SizeRequest::Take(take),
            probe,
            confirmation: Some(confirmation),
        }
    }

    const fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    fn is_waiting(&self) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|in_flight| self.confirms || !in_flight.overdue)
    }

    /// Whether the session host was not even sent what the page wants. What is so already may be the
    /// doing of something else until then.
    fn is_still_to_be_written(&self) -> bool {
        self.wish.as_ref().is_some_and(|wish| {
            let is_waiting = self
                .in_flight
                .as_ref()
                .is_some_and(|in_flight| !in_flight.written);
            !wish.written && (wish.take || is_waiting)
        })
    }

    /// Whether what was written is so while nothing may ever come that says it was done: there is
    /// nothing to read when it was so before.
    fn is_so_unconfirmed(&self) -> bool {
        !self.confirms
            && !self.catching_up
            && self
                .in_flight
                .as_ref()
                .is_some_and(|in_flight| in_flight.written && self.is_done(in_flight.take))
    }

    fn is_done(&self, take: Size) -> bool {
        self.responder && self.size == Some(take)
    }

    fn takes_another_size(&self) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|in_flight| self.size != Some(in_flight.take))
    }

    /// Whether what the page wants is so.
    fn is_granted(&self) -> bool {
        self.wish.as_ref().is_some_and(|wish| {
            if wish.active {
                self.is_done(wish.room)
            } else {
                !self.responder
            }
        })
    }

    fn outcome(&self) -> SizeOutcome {
        if self.is_granted() && !(self.late && self.is_still_to_be_written()) {
            SizeOutcome::Applied
        } else if self.late {
            SizeOutcome::NotYet
        } else {
            SizeOutcome::Refused
        }
    }
}

impl Wish {
    /// What the page wants by `wish`. A take that is still to be done stays one until the page
    /// gives the size up.
    fn latest(wish: SizeWish, before: Option<&Self>) -> Self {
        let active = wish.want != Want::Release;
        let takes = wish.want == Want::Take;
        Self {
            active,
            taking: takes || (active && before.is_some_and(|before| before.taking)),
            take: takes || (active && before.is_some_and(|before| before.take)),
            written: false,
            room: wish.room,
            seq: wish.seq,
        }
    }
}

#[cfg(test)]
mod tests;
