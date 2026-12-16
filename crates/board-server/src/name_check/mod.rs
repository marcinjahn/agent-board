//! The name check: whether the machine's local name (`workstation.local`) is answered, over
//! multicast DNS, with an address the board listens on.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

pub(crate) mod message;
pub(crate) mod query;
pub(crate) mod schedule;

/// The multicast DNS group and port.
const MDNS_GROUP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);

/// Where the name check asks, from which addresses, and how often.
#[derive(Debug, Clone)]
pub struct NameCheckSettings {
    /// Where the query goes; the mDNS group `224.0.0.251:5353` by default.
    pub destination: SocketAddrV4,
    pub sources: NameCheckSources,
    /// How long the query waits for answers (default 2 s).
    pub timeout: Duration,
    /// How old a result may be before a request for the addresses asks for a new check (default
    /// 60 s).
    pub max_age: Duration,
    /// How often the check runs on its own (default 5 min).
    pub interval: Duration,
}

impl Default for NameCheckSettings {
    fn default() -> Self {
        Self {
            destination: MDNS_GROUP,
            sources: NameCheckSources::ListenAddresses,
            timeout: Duration::from_secs(2),
            max_age: Duration::from_secs(60),
            interval: Duration::from_mins(5),
        }
    }
}

/// The addresses the name check queries from, which are also the board's addresses that the
/// answers are compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameCheckSources {
    /// The configured listen addresses that are private, IPv4, neither loopback nor a wildcard,
    /// and listening (the default). mDNS does not cross a tailnet, and the addresses a wildcard
    /// stands for are unknown.
    ListenAddresses,
    /// Exactly these addresses, for a test that answers on loopback.
    Fixed(Vec<Ipv4Addr>),
}

/// What one name check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameCheckOutcome {
    /// The local name was answered with one of the addresses the query went out from.
    Passed,
    /// The local name was answered, but only with other addresses.
    OtherAddresses,
    NotAnswered,
}

impl NameCheckOutcome {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::OtherAddresses => "other addresses",
            Self::NotAnswered => "not answered",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NameCheckOutcome;

    #[test]
    fn outcomes_have_their_reported_names() {
        assert_eq!(NameCheckOutcome::Passed.as_str(), "passed");
        assert_eq!(NameCheckOutcome::OtherAddresses.as_str(), "other addresses");
        assert_eq!(NameCheckOutcome::NotAnswered.as_str(), "not answered");
    }
}
