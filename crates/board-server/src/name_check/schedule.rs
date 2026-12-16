//! Keeps the result of the name check up to date in the background, so that a request reads the
//! last result and never waits for the network.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use board_core::listen::{AddressClass, ListenAddresses};
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::{NameCheckOutcome, NameCheckSettings, NameCheckSources, query};
use crate::addresses::{ListenStates, is_listening};
use crate::state::AppState;

/// The name check of a running board: its settings, its last result, and the means to ask the
/// background loop for a new one.
pub(crate) struct NameCheck {
    settings: NameCheckSettings,
    last: Mutex<Option<CheckResult>>,
    wake: Notify,
}

/// What one check found, from which addresses, and when.
#[derive(Debug, Clone)]
struct CheckResult {
    sources: Vec<Ipv4Addr>,
    outcome: NameCheckOutcome,
    checked_at: Instant,
}

/// The name check as a request sees it.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no endpoint reports the name check yet")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameCheckStatus {
    /// No result for the current addresses yet.
    Pending,
    Done(NameCheckOutcome),
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no endpoint reports the name check yet")
)]
impl NameCheckStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Done(outcome) => outcome.as_str(),
        }
    }
}

impl NameCheck {
    pub(crate) fn new(settings: NameCheckSettings) -> Self {
        Self {
            settings,
            last: Mutex::new(None),
            wake: Notify::new(),
        }
    }

    /// The addresses to query from, in configured order.
    pub(crate) fn sources(&self, listen: &ListenAddresses, states: &ListenStates) -> Vec<Ipv4Addr> {
        match &self.settings.sources {
            NameCheckSources::Fixed(addresses) => addresses.clone(),
            NameCheckSources::ListenAddresses => {
                let states = states.snapshot();
                listen
                    .addresses()
                    .iter()
                    .filter_map(|&address| match address {
                        IpAddr::V4(address) => Some(address),
                        IpAddr::V6(_) => None,
                    })
                    .filter(|address| !address.is_loopback() && !address.is_unspecified())
                    .filter(|&address| AddressClass::of(address.into()) == AddressClass::Private)
                    .filter(|&address| is_listening(listen, &states, address.into()))
                    .collect()
            }
        }
    }

    /// The last result if it was found for exactly `sources`, without waiting for the network.
    /// The background loop is woken to check again when there is no such result or it is older
    /// than the maximum age; with no sources there is nothing to check.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no endpoint reports the name check yet")
    )]
    pub(crate) fn status(&self, sources: &[Ipv4Addr]) -> NameCheckStatus {
        if sources.is_empty() {
            return NameCheckStatus::Pending;
        }
        let found = self
            .lock()
            .as_ref()
            .filter(|last| last.sources == sources)
            .map(|last| (last.outcome, last.checked_at));
        if let Some((outcome, checked_at)) = found {
            if self.is_stale(checked_at) {
                self.wake.notify_one();
            }
            NameCheckStatus::Done(outcome)
        } else {
            self.wake.notify_one();
            NameCheckStatus::Pending
        }
    }

    /// Checks `name` from `sources`, unless they are none or a result for them is still fresh,
    /// and keeps the result.
    async fn refresh(&self, name: &str, sources: Vec<Ipv4Addr>) {
        if sources.is_empty() || !self.is_due(&sources) {
            return;
        }
        let settings = &self.settings;
        let outcome = query::ask(name, &sources, settings.destination, settings.timeout).await;
        let previous = self.lock().replace(CheckResult {
            sources,
            outcome,
            checked_at: Instant::now(),
        });
        if previous.is_none_or(|previous| previous.outcome != outcome) {
            tracing::info!("name check of {name}: {}", outcome.as_str());
        }
    }

    fn is_due(&self, sources: &[Ipv4Addr]) -> bool {
        self.lock()
            .as_ref()
            .is_none_or(|last| last.sources != sources || self.is_stale(last.checked_at))
    }

    fn is_stale(&self, checked_at: Instant) -> bool {
        checked_at.elapsed() > self.settings.max_age
    }

    fn lock(&self) -> MutexGuard<'_, Option<CheckResult>> {
        // Every update replaces the whole result, so a panic cannot leave it half-written.
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Checks the local name at start, every interval, and whenever woken, until `shutdown`; a query
/// in flight then is abandoned. As only this loop queries, one query runs at a time, and wakes
/// during a query amount to one more look at whether a check is due.
pub(crate) async fn run(app: Arc<AppState>, shutdown: CancellationToken) {
    let Some(local_name) = app.config.listen.local_name() else {
        return;
    };
    let name = local_name.name();
    let check = &app.name_check;
    loop {
        let sources = check.sources(&app.config.listen, &app.listen_states);
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = check.refresh(&name, sources) => {}
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = check.wake.notified() => {}
            () = tokio::time::sleep(check.settings.interval) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{SocketAddr, SocketAddrV4};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::net::UdpSocket;

    use super::*;
    use crate::addresses::AddressState;
    use crate::name_check::message;

    const NAME: &str = "workstation.local";
    const LOOPBACK: Ipv4Addr = Ipv4Addr::LOCALHOST;

    /// A responder on loopback that answers every query for `NAME` with loopback, and counts them.
    async fn responder() -> (SocketAddrV4, Arc<AtomicUsize>) {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let SocketAddr::V4(local) = socket.local_addr().unwrap() else {
            unreachable!("bound to an IPv4 address");
        };
        let queries = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&queries);
        tokio::spawn(async move {
            let mut buffer = [0; 512];
            while let Ok((_, sender)) = socket.recv_from(&mut buffer).await {
                counted.fetch_add(1, Ordering::SeqCst);
                let id = u16::from_be_bytes([buffer[0], buffer[1]]);
                let mut answer = message::query(id, NAME);
                answer[2..4].copy_from_slice(&0x8400u16.to_be_bytes());
                answer[6..8].copy_from_slice(&1u16.to_be_bytes());
                answer.extend_from_slice(&[0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 10, 0, 4]);
                answer.extend_from_slice(&LOOPBACK.octets());
                let _ = socket.send_to(&answer, sender).await;
            }
        });
        (local, queries)
    }

    fn check(destination: SocketAddrV4, max_age: Duration) -> NameCheck {
        NameCheck::new(NameCheckSettings {
            destination,
            sources: NameCheckSources::Fixed(vec![LOOPBACK]),
            timeout: Duration::from_secs(5),
            max_age,
            ..NameCheckSettings::default()
        })
    }

    /// Whether the loop has been woken, which uses the wake up.
    async fn woken(check: &NameCheck) -> bool {
        tokio::time::timeout(Duration::from_millis(50), check.wake.notified())
            .await
            .is_ok()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[tokio::test]
    async fn status_is_pending_before_any_result_and_wakes_the_loop() {
        let (destination, _) = responder().await;
        let check = check(destination, Duration::from_secs(60));

        assert_eq!(check.status(&[LOOPBACK]), NameCheckStatus::Pending);
        assert!(woken(&check).await);
    }

    #[tokio::test]
    async fn a_fresh_result_is_reported_without_waking_the_loop() {
        let (destination, queries) = responder().await;
        let check = check(destination, Duration::from_secs(60));

        check.refresh(NAME, vec![LOOPBACK]).await;
        let status = check.status(&[LOOPBACK]);

        assert_eq!(status, NameCheckStatus::Done(NameCheckOutcome::Passed));
        assert_eq!(status.as_str(), "passed");
        assert!(!woken(&check).await);
        check.refresh(NAME, vec![LOOPBACK]).await;
        assert_eq!(queries.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn an_old_result_is_still_reported_and_wakes_the_loop() {
        let (destination, queries) = responder().await;
        let check = check(destination, Duration::from_millis(50));

        check.refresh(NAME, vec![LOOPBACK]).await;
        tokio::time::sleep(Duration::from_millis(100)).await;

        assert_eq!(
            check.status(&[LOOPBACK]),
            NameCheckStatus::Done(NameCheckOutcome::Passed)
        );
        assert!(woken(&check).await);
        check.refresh(NAME, vec![LOOPBACK]).await;
        assert_eq!(queries.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_result_for_other_sources_is_pending_and_wakes_the_loop() {
        let (destination, _) = responder().await;
        let check = check(destination, Duration::from_secs(60));

        check.refresh(NAME, vec![LOOPBACK]).await;

        assert_eq!(
            check.status(&[LOOPBACK, Ipv4Addr::new(192, 168, 1, 20)]),
            NameCheckStatus::Pending
        );
        assert!(woken(&check).await);
    }

    #[tokio::test]
    async fn with_no_sources_nothing_is_sent_and_the_loop_is_not_woken() {
        let (destination, queries) = responder().await;
        let check = check(destination, Duration::from_secs(60));

        check.refresh(NAME, vec![]).await;

        assert_eq!(check.status(&[]), NameCheckStatus::Pending);
        assert_eq!(NameCheckStatus::Pending.as_str(), "pending");
        assert!(!woken(&check).await);
        assert_eq!(queries.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn fixed_sources_are_taken_as_they_are() {
        let check = NameCheck::new(NameCheckSettings {
            sources: NameCheckSources::Fixed(vec![LOOPBACK]),
            ..NameCheckSettings::default()
        });
        let listen = ListenAddresses::new(vec![ip("192.168.1.20")], vec![]);
        let states = ListenStates::new(listen.extra());

        assert_eq!(check.sources(&listen, &states), vec![LOOPBACK]);
    }

    #[test]
    fn listen_address_sources_are_the_listening_private_ipv4_addresses() {
        let check = NameCheck::new(NameCheckSettings::default());
        let listen = ListenAddresses::new(
            [
                "192.168.1.20",
                "192.168.1.21",
                "127.0.0.2",
                "100.101.102.103",
                "fd00::20",
            ]
            .into_iter()
            .map(ip)
            .collect(),
            vec![],
        );
        let states = ListenStates::new(listen.extra());
        for address in ["192.168.1.20", "127.0.0.2", "100.101.102.103", "fd00::20"] {
            states.set(ip(address), AddressState::Listening);
        }
        states.set(ip("192.168.1.21"), AddressState::Failed("busy".to_owned()));

        assert_eq!(
            check.sources(&listen, &states),
            vec![Ipv4Addr::new(192, 168, 1, 20)]
        );
    }

    #[test]
    fn an_address_beside_the_wildcard_is_a_source_and_the_wildcard_is_not() {
        let check = NameCheck::new(NameCheckSettings::default());
        let listen = ListenAddresses::new(vec![ip("0.0.0.0"), ip("10.0.0.5")], vec![]);
        let states = ListenStates::new(listen.extra());

        assert_eq!(
            check.sources(&listen, &states),
            vec![Ipv4Addr::new(10, 0, 0, 5)]
        );
    }
}
