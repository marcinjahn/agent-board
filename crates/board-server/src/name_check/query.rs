//! One name check: the question goes out from each given address, and the answers decide the
//! outcome.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use tokio::net::UdpSocket;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::NameCheckOutcome;
use super::message;

/// Larger than any datagram a responder sends on an Ethernet link.
const RECEIVE_BUFFER: usize = 9000;
/// mDNS requires a TTL of 255 for multicast packets.
const MULTICAST_TTL: u32 = 255;

/// What the answers received on one socket amount to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Heard {
    Nothing,
    OtherAddresses,
    OwnAddress,
}

/// Sends one question for the A record of `name` to `destination` from each of `sources`, and
/// waits up to `timeout` for answers to it.
///
/// The question goes out from an ephemeral port, not from the mDNS port that the host's own
/// responder holds, so the responder treats it as a legacy unicast query (RFC 6762 section 6.7)
/// and answers by unicast to the sending socket. The system resolver is not involved.
pub(crate) async fn ask(
    name: &str,
    sources: &[Ipv4Addr],
    destination: SocketAddrV4,
    timeout: Duration,
) -> NameCheckOutcome {
    let id = query_id();
    let packet = message::query(id, name);
    let mut sockets = Vec::new();
    for &source in sources {
        match send_from(source, destination, &packet).await {
            Ok(socket) => sockets.push(socket),
            Err(error) => tracing::debug!(%source, %error, "name check query not sent"),
        }
    }
    if sockets.is_empty() {
        return NameCheckOutcome::NotAnswered;
    }

    let deadline = Instant::now() + timeout;
    let mut listeners = JoinSet::new();
    for socket in sockets {
        listeners.spawn(listen(
            socket,
            id,
            name.to_owned(),
            sources.to_vec(),
            deadline,
        ));
    }
    let mut heard = Heard::Nothing;
    while let Some(result) = listeners.join_next().await {
        match result {
            Ok(Heard::OwnAddress) => return NameCheckOutcome::Passed,
            Ok(Heard::OtherAddresses) => heard = Heard::OtherAddresses,
            Ok(Heard::Nothing) | Err(_) => {}
        }
    }
    match heard {
        Heard::Nothing => NameCheckOutcome::NotAnswered,
        Heard::OtherAddresses | Heard::OwnAddress => NameCheckOutcome::OtherAddresses,
    }
}

/// An ID that differs between calls and that a stray packet is unlikely to carry by chance.
fn query_id() -> u16 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    u16::try_from(nanos & 0xffff).unwrap_or_default()
}

/// A socket bound to `source` that has sent `packet` to `destination`.
async fn send_from(
    source: Ipv4Addr,
    destination: SocketAddrV4,
    packet: &[u8],
) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.bind(&SockAddr::from(SocketAddrV4::new(source, 0)))?;
    socket.set_multicast_if_v4(&source)?;
    socket.set_multicast_ttl_v4(MULTICAST_TTL)?;
    socket.set_nonblocking(true)?;
    let socket = UdpSocket::from_std(socket.into())?;
    socket.send_to(packet, SocketAddr::V4(destination)).await?;
    Ok(socket)
}

/// Reads answers on `socket` until `deadline`, or until one carries an address of `own`.
async fn listen(
    socket: UdpSocket,
    id: u16,
    name: String,
    own: Vec<Ipv4Addr>,
    deadline: Instant,
) -> Heard {
    let mut heard = Heard::Nothing;
    let mut buffer = vec![0; RECEIVE_BUFFER];
    while let Ok(Ok(length)) = tokio::time::timeout_at(deadline, socket.recv(&mut buffer)).await {
        for address in message::answered_addresses(&buffer[..length], id, &name) {
            heard = Heard::OtherAddresses;
            if matches!(address, std::net::IpAddr::V4(v4) if own.contains(&v4)) {
                return Heard::OwnAddress;
            }
        }
    }
    heard
}

#[cfg(test)]
mod tests {
    use std::time::Instant as StdInstant;

    use super::*;

    const NAME: &str = "workstation.local";
    const TIMEOUT: Duration = Duration::from_millis(300);

    /// How the stand-in responder differs from a correct one.
    #[derive(Clone, Copy)]
    enum Reply {
        Correct,
        OtherId,
        OtherName,
        Silent,
    }

    /// A responder on loopback that answers the one query it receives with `address`.
    async fn responder(reply: Reply, address: Ipv4Addr) -> SocketAddrV4 {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let SocketAddr::V4(local) = socket.local_addr().unwrap() else {
            unreachable!("bound to an IPv4 address");
        };
        tokio::spawn(async move {
            let mut buffer = [0; 512];
            let (length, sender) = socket.recv_from(&mut buffer).await.unwrap();
            let id = u16::from_be_bytes([buffer[0], buffer[1]]);
            assert_eq!(buffer[..length], message::query(id, NAME));
            let (answer_id, answer_name) = match reply {
                Reply::Silent => return,
                Reply::Correct => (id, NAME),
                Reply::OtherId => (id.wrapping_add(1), NAME),
                Reply::OtherName => (id, "other.local"),
            };
            socket
                .send_to(&response(answer_id, answer_name, address), sender)
                .await
                .unwrap();
        });
        local
    }

    fn response(id: u16, name: &str, address: Ipv4Addr) -> Vec<u8> {
        let mut packet = message::query(id, name);
        packet[2..4].copy_from_slice(&0x8400u16.to_be_bytes());
        packet[6..8].copy_from_slice(&1u16.to_be_bytes());
        packet.extend_from_slice(&[0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 10, 0, 4]);
        packet.extend_from_slice(&address.octets());
        packet
    }

    #[tokio::test]
    async fn own_address_in_the_answer_passes() {
        let destination = responder(Reply::Correct, Ipv4Addr::LOCALHOST).await;
        let outcome = ask(
            NAME,
            &[Ipv4Addr::LOCALHOST],
            destination,
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(outcome, NameCheckOutcome::Passed);
    }

    #[tokio::test]
    async fn passing_does_not_wait_for_the_timeout() {
        let destination = responder(Reply::Correct, Ipv4Addr::LOCALHOST).await;
        let started = StdInstant::now();
        ask(
            NAME,
            &[Ipv4Addr::LOCALHOST],
            destination,
            Duration::from_secs(30),
        )
        .await;
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn other_address_in_the_answer_is_reported() {
        let destination = responder(Reply::Correct, Ipv4Addr::new(192, 168, 1, 77)).await;
        let outcome = ask(NAME, &[Ipv4Addr::LOCALHOST], destination, TIMEOUT).await;
        assert_eq!(outcome, NameCheckOutcome::OtherAddresses);
    }

    #[tokio::test]
    async fn silent_responder_is_not_answered_within_the_timeout() {
        let destination = responder(Reply::Silent, Ipv4Addr::LOCALHOST).await;
        let started = StdInstant::now();
        let outcome = ask(NAME, &[Ipv4Addr::LOCALHOST], destination, TIMEOUT).await;
        assert_eq!(outcome, NameCheckOutcome::NotAnswered);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn answer_with_another_id_is_not_answered() {
        let destination = responder(Reply::OtherId, Ipv4Addr::LOCALHOST).await;
        let outcome = ask(NAME, &[Ipv4Addr::LOCALHOST], destination, TIMEOUT).await;
        assert_eq!(outcome, NameCheckOutcome::NotAnswered);
    }

    #[tokio::test]
    async fn answer_for_another_name_is_not_answered() {
        let destination = responder(Reply::OtherName, Ipv4Addr::LOCALHOST).await;
        let outcome = ask(NAME, &[Ipv4Addr::LOCALHOST], destination, TIMEOUT).await;
        assert_eq!(outcome, NameCheckOutcome::NotAnswered);
    }

    #[tokio::test]
    async fn no_sources_is_not_answered_at_once() {
        let destination = responder(Reply::Correct, Ipv4Addr::LOCALHOST).await;
        let started = StdInstant::now();
        let outcome = ask(NAME, &[], destination, Duration::from_secs(30)).await;
        assert_eq!(outcome, NameCheckOutcome::NotAnswered);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn source_that_cannot_be_bound_is_skipped() {
        let destination = responder(Reply::Correct, Ipv4Addr::LOCALHOST).await;
        let unbindable = Ipv4Addr::new(203, 0, 113, 9);
        let outcome = ask(
            NAME,
            &[unbindable, Ipv4Addr::LOCALHOST],
            destination,
            TIMEOUT,
        )
        .await;
        assert_eq!(outcome, NameCheckOutcome::Passed);
    }
}
