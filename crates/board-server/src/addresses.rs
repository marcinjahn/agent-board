//! Whether each configured listen address is listening, as far as the code that binds the sockets
//! has found out.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use board_core::listen::ListenAddresses;

/// Where one listen address stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressState {
    /// No bind has been attempted yet.
    Waiting,
    Listening,
    /// The last bind attempt failed, with the error's text.
    Failed(String),
}

/// The state of every listen address that needs a socket of its own, shared between the code that
/// binds the sockets and the requests that report on them.
#[derive(Debug, Clone)]
pub struct ListenStates(Arc<Mutex<HashMap<IpAddr, AddressState>>>);

impl ListenStates {
    /// A record of `addresses`, each [`AddressState::Waiting`].
    pub(crate) fn new(addresses: impl IntoIterator<Item = IpAddr>) -> Self {
        let waiting = addresses
            .into_iter()
            .map(|address| (address, AddressState::Waiting))
            .collect();
        Self(Arc::new(Mutex::new(waiting)))
    }

    /// Records the state of `address`; an address that is not in the record is ignored.
    pub fn set(&self, address: IpAddr, state: AddressState) {
        if let Some(known) = self.lock().get_mut(&address) {
            *known = state;
        }
    }

    /// The state of every address in the record, as of now.
    pub(crate) fn snapshot(&self) -> HashMap<IpAddr, AddressState> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, AddressState>> {
        // Every update replaces one whole value, so a panic cannot leave the record half-written.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether the configured `address` is served: not refused, and served by the primary socket,
/// which the server cannot start without, or by a socket that `states` records as listening.
pub(crate) fn is_listening(
    listen: &ListenAddresses,
    states: &HashMap<IpAddr, AddressState>,
    address: IpAddr,
) -> bool {
    if listen.refusal().refuses(address) {
        return false;
    }
    let socket = listen.served_by(address);
    socket == listen.primary() || states.get(&socket) == Some(&AddressState::Listening)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an IP address literal")
    }

    #[test]
    fn every_address_waits_until_it_is_set_and_unknown_ones_are_ignored() {
        let states = ListenStates::new([ip("192.168.1.20"), ip("::")]);
        states.set(ip("192.168.1.20"), AddressState::Failed("busy".to_owned()));
        states.set(ip("10.0.0.1"), AddressState::Listening);

        let snapshot = states.snapshot();
        assert_eq!(snapshot.len(), 2);
        assert_eq!(
            snapshot[&ip("192.168.1.20")],
            AddressState::Failed("busy".to_owned())
        );
        assert_eq!(snapshot[&ip("::")], AddressState::Waiting);
    }

    #[test]
    fn a_clone_shares_the_record() {
        let states = ListenStates::new([ip("::")]);
        states.clone().set(ip("::"), AddressState::Listening);
        assert_eq!(states.snapshot()[&ip("::")], AddressState::Listening);
    }

    #[test]
    fn an_address_listens_when_its_socket_does_and_it_is_not_refused() {
        let listen = ListenAddresses::new(
            vec![ip("192.168.1.20"), ip("192.168.1.21"), ip("203.0.113.5")],
            vec![],
        );
        let states = HashMap::from([
            (ip("192.168.1.20"), AddressState::Listening),
            (ip("192.168.1.21"), AddressState::Failed("busy".to_owned())),
            (ip("203.0.113.5"), AddressState::Listening),
        ]);

        assert!(is_listening(&listen, &states, ip("192.168.1.20")));
        assert!(!is_listening(&listen, &states, ip("192.168.1.21")));
        assert!(!is_listening(&listen, &states, ip("203.0.113.5")));
        assert!(!is_listening(&listen, &HashMap::new(), ip("192.168.1.20")));
    }

    #[test]
    fn an_address_served_by_the_wildcard_listens_with_it() {
        let listen = ListenAddresses::new(vec![ip("0.0.0.0"), ip("10.0.0.5")], vec![]);
        assert!(is_listening(&listen, &HashMap::new(), ip("10.0.0.5")));
        assert!(is_listening(&listen, &HashMap::new(), ip("0.0.0.0")));
    }
}
