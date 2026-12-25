//! Whether the user is at this PC, told by one or more sources.
//!
//! A source watches one signal and answers from what it last saw, so asking never waits.
//! [`PresenceMonitor`] joins the answers and is all that a reader knows.

pub mod compositor;

/// What a source, or all of them together, can say about the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    AtHost,
    Away,
    /// Nothing can be said: the signal cannot be read at the moment.
    NoSignal,
}

/// One signal of the user's presence.
pub trait PresenceSource: Send + Sync {
    /// The signal's name, for people.
    fn name(&self) -> &'static str;

    /// What the signal says right now, without waiting for it.
    fn presence(&self) -> Presence;

    /// Tells the source to end its work, without waiting for that. It then has no signal.
    fn stop(&self);
}

/// The joined value of all sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresenceReading {
    pub presence: Presence,
    /// The name of the signal the value comes from, `None` when there is no signal.
    pub signal: Option<&'static str>,
}

/// The sources of the user's presence, read as one.
pub struct PresenceMonitor {
    sources: Vec<Box<dyn PresenceSource>>,
}

impl PresenceMonitor {
    #[must_use]
    pub fn new(sources: Vec<Box<dyn PresenceSource>>) -> Self {
        Self { sources }
    }

    /// What is known right now, without waiting.
    #[must_use]
    pub fn current(&self) -> PresenceReading {
        join(
            self.sources
                .iter()
                .map(|source| (source.name(), source.presence())),
        )
    }

    /// Tells every source to end its work, without waiting for that.
    pub fn stop(&self) {
        for source in &self.sources {
            source.stop();
        }
    }
}

/// One source that says "away" is enough, and one without a signal has no say. Of sources that
/// say the same, the first is named.
fn join(answers: impl Iterator<Item = (&'static str, Presence)>) -> PresenceReading {
    let mut joined = PresenceReading {
        presence: Presence::NoSignal,
        signal: None,
    };
    for (name, presence) in answers {
        let decides = match presence {
            Presence::Away => joined.presence != Presence::Away,
            Presence::AtHost => joined.presence == Presence::NoSignal,
            Presence::NoSignal => false,
        };
        if decides {
            joined = PresenceReading {
                presence,
                signal: Some(name),
            };
        }
    }
    joined
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use std::sync::{Arc, Mutex, PoisonError};

    use super::{Presence, PresenceSource};

    /// A source whose presence a test sets by hand. Clones share the value, so that a test keeps
    /// one and gives the other to a [`PresenceMonitor`](super::PresenceMonitor).
    #[derive(Debug, Clone)]
    pub struct PresenceByHand {
        name: &'static str,
        presence: Arc<Mutex<Presence>>,
    }

    impl PresenceByHand {
        #[must_use]
        pub fn new(name: &'static str, presence: Presence) -> Self {
            Self {
                name,
                presence: Arc::new(Mutex::new(presence)),
            }
        }

        pub fn set(&self, presence: Presence) {
            *self.presence.lock().unwrap_or_else(PoisonError::into_inner) = presence;
        }
    }

    impl PresenceSource for PresenceByHand {
        fn name(&self) -> &'static str {
            self.name
        }

        fn presence(&self) -> Presence {
            *self.presence.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn stop(&self) {
            self.set(Presence::NoSignal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Presence::{AtHost, Away, NoSignal};
    use super::test_support::PresenceByHand;
    use super::*;

    fn joined(answers: &[(&'static str, Presence)]) -> (Presence, Option<&'static str>) {
        let reading = join(answers.iter().copied());
        (reading.presence, reading.signal)
    }

    #[test]
    fn one_source_that_says_away_is_enough() {
        assert_eq!(joined(&[("a", AtHost), ("b", Away)]), (Away, Some("b")));
        assert_eq!(joined(&[("a", Away), ("b", AtHost)]), (Away, Some("a")));
        assert_eq!(joined(&[("a", Away), ("b", Away)]), (Away, Some("a")));
    }

    #[test]
    fn a_source_without_a_signal_has_no_say() {
        assert_eq!(
            joined(&[("a", NoSignal), ("b", AtHost)]),
            (AtHost, Some("b"))
        );
        assert_eq!(joined(&[("a", Away), ("b", NoSignal)]), (Away, Some("a")));
    }

    #[test]
    fn without_any_signal_none_is_named() {
        assert_eq!(joined(&[]), (NoSignal, None));
        assert_eq!(joined(&[("a", NoSignal)]), (NoSignal, None));
    }

    #[test]
    fn a_reader_sees_a_change_of_a_source_until_the_monitor_is_stopped() {
        let source = PresenceByHand::new("by hand", AtHost);
        let monitor = PresenceMonitor::new(vec![Box::new(source.clone())]);
        assert_eq!(monitor.current().presence, AtHost);

        source.set(Away);
        assert_eq!(monitor.current().presence, Away);
        assert_eq!(monitor.current().signal, Some("by hand"));

        monitor.stop();
        assert_eq!(monitor.current().presence, NoSignal);
    }
}
