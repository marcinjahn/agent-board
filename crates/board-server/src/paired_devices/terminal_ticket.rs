//! The terminal tickets that were not used yet. They are kept in memory only.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use board_session_host::secret::{SecretDigest, TerminalTicket};

pub(super) const LIFE: Duration = Duration::from_secs(30);

struct Unused {
    /// The path of the terminal it opens.
    terminal: String,
    device: SecretDigest,
    made: Instant,
}

/// The unused tickets, by their digests.
#[derive(Default)]
pub(super) struct TerminalTickets(HashMap<SecretDigest, Unused>);

impl TerminalTickets {
    pub fn make(
        &mut self,
        terminal: String,
        device: SecretDigest,
        now: Instant,
    ) -> Result<TerminalTicket, getrandom::Error> {
        self.0.retain(|_, ticket| ticket.is_live(now));
        let ticket = TerminalTicket::random()?;
        self.0.insert(
            ticket.digest(),
            Unused {
                terminal,
                device,
                made: now,
            },
        );
        Ok(ticket)
    }

    /// The device whose ticket for `terminal` the `text` shows. The ticket is used up by this, also
    /// when it is for another terminal.
    pub fn spend(&mut self, text: &str, terminal: &str, now: Instant) -> Option<SecretDigest> {
        let ticket = self.0.remove(&TerminalTicket::shown(text)?.digest())?;
        ticket.device_at(terminal, now)
    }

    /// What [`TerminalTickets::spend`] would answer, without using the ticket up.
    pub fn peek(&self, text: &str, terminal: &str, now: Instant) -> Option<SecretDigest> {
        self.0
            .get(&TerminalTicket::shown(text)?.digest())?
            .device_at(terminal, now)
    }

    pub fn end_those_of(&mut self, device: &SecretDigest) {
        self.0.retain(|_, ticket| ticket.device != *device);
    }
}

impl Unused {
    fn is_live(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.made) < LIFE
    }

    fn device_at(&self, terminal: &str, now: Instant) -> Option<SecretDigest> {
        (self.is_live(now) && self.terminal == terminal).then_some(self.device)
    }
}

#[cfg(test)]
mod tests {
    use board_session_host::secret::DeviceToken;

    use super::*;

    const TERMINAL: &str = "/api/sessions/s/terminal";

    fn device(text: &str) -> SecretDigest {
        DeviceToken::shown(text).unwrap().digest()
    }

    #[test]
    fn a_terminal_ticket_is_good_once_for_its_terminal() {
        let now = Instant::now();
        let phone = device("abd_phone");
        let mut tickets = TerminalTickets::default();
        let ticket = tickets.make(TERMINAL.to_owned(), phone, now).unwrap();

        assert_eq!(tickets.spend(ticket.expose(), TERMINAL, now), Some(phone));
        assert_eq!(tickets.spend(ticket.expose(), TERMINAL, now), None);
    }

    #[test]
    fn a_terminal_ticket_shown_at_another_terminal_is_used_up() {
        let now = Instant::now();
        let mut tickets = TerminalTickets::default();
        let ticket = tickets
            .make(TERMINAL.to_owned(), device("abd_phone"), now)
            .unwrap();

        for terminal in ["/api/sessions/t/terminal", TERMINAL] {
            assert_eq!(tickets.spend(ticket.expose(), terminal, now), None);
        }
    }

    #[test]
    fn a_terminal_ticket_ends_after_its_time_and_not_before() {
        let start = Instant::now();
        let phone = device("abd_phone");
        let mut tickets = TerminalTickets::default();
        let in_time = tickets.make(TERMINAL.to_owned(), phone, start).unwrap();
        let late = tickets.make(TERMINAL.to_owned(), phone, start).unwrap();

        let just_before = start + LIFE.saturating_sub(Duration::from_secs(1));
        assert_eq!(
            tickets.spend(in_time.expose(), TERMINAL, just_before),
            Some(phone)
        );
        assert_eq!(tickets.spend(late.expose(), TERMINAL, start + LIFE), None);
    }

    #[test]
    fn the_terminal_tickets_of_one_device_end_alone() {
        let now = Instant::now();
        let (phone, tablet) = (device("abd_phone"), device("abd_tablet"));
        let mut tickets = TerminalTickets::default();
        let of_phone = tickets.make(TERMINAL.to_owned(), phone, now).unwrap();
        let of_tablet = tickets.make(TERMINAL.to_owned(), tablet, now).unwrap();

        tickets.end_those_of(&phone);

        assert_eq!(tickets.spend(of_phone.expose(), TERMINAL, now), None);
        assert_eq!(
            tickets.spend(of_tablet.expose(), TERMINAL, now),
            Some(tablet)
        );
    }

    #[test]
    fn a_text_that_is_no_terminal_ticket_opens_nothing() {
        let mut tickets = TerminalTickets::default();

        for text in ["", "abt_", "abt_example", "abd_example", "something"] {
            assert_eq!(tickets.spend(text, TERMINAL, Instant::now()), None);
        }
    }
}
