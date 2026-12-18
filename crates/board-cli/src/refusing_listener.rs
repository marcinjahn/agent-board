//! A listener that closes the connections arriving on public addresses.
//!
//! The decision is made per connection, by the address the connection arrived on: a socket bound
//! to a wildcard (`0.0.0.0`, `::`) receives connections on every address of the machine, so its
//! own address does not tell whether a connection came in on a public one.

use std::collections::HashSet;
use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, SocketAddr};

use axum::serve::{IncomingStream, Listener};
use axum::{Extension, Router};
use board_core::listen::PublicAddressRefusal;
use tokio::net::TcpStream;

/// A connection that knows the local address it arrived on.
pub(crate) trait LocalAddress {
    fn local_address(&self) -> io::Result<SocketAddr>;
}

impl LocalAddress for TcpStream {
    fn local_address(&self) -> io::Result<SocketAddr> {
        self.local_addr()
    }
}

/// Serves `router` so that every request carries the peer's address as `ConnectInfo`.
///
/// This stands in for `Router::into_make_service_with_connect_info`, which needs a `Connected`
/// implementation for the stream of the listener; neither that trait nor `SocketAddr` is local,
/// so one cannot be written for a stream of `RefusingListener`.
pub(crate) fn with_peer_address<L>(
    router: Router,
) -> impl for<'a> tower::Service<
    IncomingStream<'a, RefusingListener<L>>,
    Response = Router,
    Error = Infallible,
    Future: Send,
> + Clone
where
    L: Listener<Addr = SocketAddr>,
    L::Io: LocalAddress,
{
    tower::service_fn(move |stream: IncomingStream<'_, RefusingListener<L>>| {
        let peer = axum::extract::ConnectInfo(*stream.remote_addr());
        let router = router.clone();
        async move { Ok(router.layer(Extension(peer))) }
    })
}

/// Wraps `inner` and closes, before anything of it is read, every connection that the
/// public-address refusal refuses.
pub(crate) struct RefusingListener<L> {
    inner: L,
    refusal: PublicAddressRefusal,
    reported: HashSet<IpAddr>,
}

impl<L> RefusingListener<L> {
    pub(crate) fn new(inner: L, refusal: PublicAddressRefusal) -> Self {
        Self {
            inner,
            refusal,
            reported: HashSet::new(),
        }
    }

    /// Warns once per address, so that a scan of a public address does not flood the log.
    fn report_refused(&mut self, address: IpAddr) {
        if self.reported.insert(address) {
            tracing::warn!(
                "closed a connection that arrived on {address}, a public address; set SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES=1 to serve public addresses"
            );
        } else {
            tracing::debug!("closed a connection that arrived on {address}, a public address");
        }
    }
}

impl<L> Listener for RefusingListener<L>
where
    L: Listener,
    L::Io: LocalAddress,
{
    type Io = L::Io;
    type Addr = L::Addr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (connection, peer) = self.inner.accept().await;
            match connection.local_address() {
                Ok(local) if self.refusal.refuses(local.ip()) => {
                    drop(connection);
                    self.report_refused(local.ip());
                }
                Ok(_) => return (connection, peer),
                Err(error) => {
                    drop(connection);
                    tracing::debug!("closed a connection whose local address is unknown: {error}");
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.inner.local_addr()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

    use std::collections::VecDeque;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::{Context, Poll};
    use std::time::Duration;

    use board_core::listen::ListenAddresses;
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream, ReadBuf};

    use super::*;

    /// One end of an in-memory connection, with the local address it arrived on and a record of
    /// whether anything read from it.
    struct Connection {
        stream: DuplexStream,
        local: Option<SocketAddr>,
        read_from: Arc<AtomicBool>,
    }

    impl LocalAddress for Connection {
        fn local_address(&self) -> io::Result<SocketAddr> {
            self.local
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))
        }
    }

    impl AsyncRead for Connection {
        fn poll_read(
            mut self: Pin<&mut Self>,
            context: &mut Context<'_>,
            buffer: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            self.read_from.store(true, Ordering::SeqCst);
            Pin::new(&mut self.stream).poll_read(context, buffer)
        }
    }

    impl AsyncWrite for Connection {
        fn poll_write(
            mut self: Pin<&mut Self>,
            context: &mut Context<'_>,
            buffer: &[u8],
        ) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.stream).poll_write(context, buffer)
        }

        fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.stream).poll_flush(context)
        }

        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            context: &mut Context<'_>,
        ) -> Poll<io::Result<()>> {
            Pin::new(&mut self.stream).poll_shutdown(context)
        }
    }

    /// The client's side of a queued connection.
    struct Peer {
        stream: DuplexStream,
        read_from: Arc<AtomicBool>,
    }

    impl Peer {
        async fn closed_unread(mut self) -> bool {
            let mut buffer = [0; 16];
            let read = self.stream.read(&mut buffer).await.expect("a read");
            read == 0 && !self.read_from.load(Ordering::SeqCst)
        }
    }

    /// Hands out the queued connections, then waits forever as a real listener does.
    #[derive(Default)]
    struct Queued {
        connections: VecDeque<(Connection, SocketAddr)>,
    }

    impl Queued {
        async fn connect(&mut self, local: Option<SocketAddr>) -> Peer {
            let (server, mut client) = tokio::io::duplex(64);
            client
                .write_all(b"GET / HTTP/1.1\r\n")
                .await
                .expect("a write");
            let read_from = Arc::new(AtomicBool::new(false));
            let connection = Connection {
                stream: server,
                local,
                read_from: Arc::clone(&read_from),
            };
            self.connections.push_back((connection, peer_address()));
            Peer {
                stream: client,
                read_from,
            }
        }
    }

    impl Listener for Queued {
        type Io = Connection;
        type Addr = SocketAddr;

        async fn accept(&mut self) -> (Self::Io, Self::Addr) {
            match self.connections.pop_front() {
                Some(connection) => connection,
                None => std::future::pending().await,
            }
        }

        fn local_addr(&self) -> io::Result<Self::Addr> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    fn peer_address() -> SocketAddr {
        "192.168.1.77:51000".parse().expect("a socket address")
    }

    fn on(address: &str) -> SocketAddr {
        let ip: IpAddr = address.parse().expect("an IP address");
        SocketAddr::new(ip, 8080)
    }

    fn in_force() -> PublicAddressRefusal {
        PublicAddressRefusal::default()
    }

    fn lifted() -> PublicAddressRefusal {
        ListenAddresses::default()
            .allow_public_addresses(true)
            .refusal()
    }

    /// What one `accept` returns at once, or `None` when it would wait for another connection.
    async fn accept_now(
        listener: &mut RefusingListener<Queued>,
    ) -> Option<(Connection, SocketAddr)> {
        tokio::time::timeout(Duration::ZERO, listener.accept())
            .await
            .ok()
    }

    #[tokio::test]
    async fn a_connection_on_a_public_address_closed_unread() {
        for address in ["203.0.113.5", "2001:db8::5", "8.8.8.8"] {
            let mut queued = Queued::default();
            let peer = queued.connect(Some(on(address))).await;
            let mut listener = RefusingListener::new(queued, in_force());

            assert!(accept_now(&mut listener).await.is_none(), "{address}");
            assert!(peer.closed_unread().await, "{address}");
        }
    }

    #[tokio::test]
    async fn a_connection_on_a_private_address_is_returned_unchanged() {
        for address in [
            "192.168.1.5",
            "127.0.0.1",
            "::1",
            "100.101.102.103",
            "fd7a:115c:a1e0::1",
        ] {
            let mut queued = Queued::default();
            let _peer = queued.connect(Some(on(address))).await;
            let mut listener = RefusingListener::new(queued, in_force());

            let (connection, peer) = accept_now(&mut listener).await.expect("a connection");

            assert_eq!(connection.local, Some(on(address)));
            assert_eq!(peer, peer_address());
        }
    }

    #[tokio::test]
    async fn the_accept_that_refuses_a_connection_returns_the_next_one() {
        let mut queued = Queued::default();
        let refused = queued.connect(Some(on("203.0.113.5"))).await;
        let _served = queued.connect(Some(on("192.168.1.5"))).await;
        let mut listener = RefusingListener::new(queued, in_force());

        let (connection, _) = accept_now(&mut listener).await.expect("a connection");

        assert_eq!(connection.local, Some(on("192.168.1.5")));
        assert!(refused.closed_unread().await);
    }

    #[tokio::test]
    async fn with_the_refusal_lifted_a_public_address_is_served() {
        let mut queued = Queued::default();
        let _peer = queued.connect(Some(on("203.0.113.5"))).await;
        let mut listener = RefusingListener::new(queued, lifted());

        let (connection, _) = accept_now(&mut listener).await.expect("a connection");

        assert_eq!(connection.local, Some(on("203.0.113.5")));
    }

    #[tokio::test]
    async fn a_connection_without_a_local_address_is_closed_and_skipped() {
        let mut queued = Queued::default();
        let unknown = queued.connect(None).await;
        let _served = queued.connect(Some(on("127.0.0.1"))).await;
        let mut listener = RefusingListener::new(queued, in_force());

        let (connection, _) = accept_now(&mut listener).await.expect("a connection");

        assert_eq!(connection.local, Some(on("127.0.0.1")));
        assert!(unknown.closed_unread().await);
    }
}
