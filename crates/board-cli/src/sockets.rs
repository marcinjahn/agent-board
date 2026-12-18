//! The sockets of the board server: binding one address, and serving the configured addresses
//! besides the one the server cannot start without.

use std::future::IntoFuture;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use board_core::listen::{ListenAddresses, PublicAddressRefusal};
use board_server::{AddressState, App, ListenStates};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::refusing_listener::{RefusingListener, with_peer_address};

const LISTEN_BACKLOG: i32 = 1024;

/// How long an address that cannot be bound waits for its next attempt.
const LISTEN_RETRY: Duration = Duration::from_secs(2);

/// Binds a listening socket on `address`.
///
/// An IPv6 socket takes IPv6 only, so that `::` never claims the IPv4 port and never clashes
/// with the socket of an IPv4 address on the same port.
///
/// # Errors
///
/// Returns the error of the failing system call.
///
/// # Panics
///
/// Panics when called outside a Tokio runtime.
pub fn bind(address: IpAddr, port: u16) -> io::Result<TcpListener> {
    let socket = Socket::new(
        Domain::for_address(SocketAddr::new(address, port)),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    socket.set_reuse_address(true)?;
    if address.is_ipv6() {
        socket.set_only_v6(true)?;
    }
    socket.bind(&SocketAddr::new(address, port).into())?;
    socket.listen(LISTEN_BACKLOG)?;
    socket.set_nonblocking(true)?;
    TcpListener::from_std(socket.into())
}

/// Serves the board on `address`, besides the socket the server cannot start without.
///
/// One bind is attempted now. An address that cannot be bound is retried in the background and
/// never stops the other sockets from serving. Connections that `refusal` refuses are closed.
/// Everything ends with the shutdown of `app`.
///
/// # Panics
///
/// Panics when called outside a Tokio runtime.
pub fn serve_extra(app: &App, address: IpAddr, port: u16, refusal: PublicAddressRefusal) {
    let extra = Extra {
        address,
        port,
        refusal,
        app: app.router(),
        states: app.listen_states().clone(),
        stop: app.shutdown().clone(),
    };
    match bind(address, port) {
        Ok(listener) => extra.serve(listener),
        Err(error) => {
            let reason = error.to_string();
            extra.fail(&reason);
            tokio::spawn(extra.bind_until_it_works(reason));
        }
    }
}

struct Extra {
    address: IpAddr,
    port: u16,
    refusal: PublicAddressRefusal,
    app: axum::Router,
    states: ListenStates,
    stop: CancellationToken,
}

impl Extra {
    fn url(&self) -> String {
        ListenAddresses::url(self.address, self.port)
    }

    fn fail(&self, reason: &str) {
        self.states
            .set(self.address, AddressState::Failed(reason.to_owned()));
    }

    fn warn_unbound(&self, reason: &str) {
        tracing::warn!(
            "cannot listen on {} yet: {reason}; trying again every {} s",
            SocketAddr::new(self.address, self.port),
            LISTEN_RETRY.as_secs()
        );
    }

    fn serve(self, listener: TcpListener) {
        self.states.set(self.address, AddressState::Listening);
        tracing::info!("listening on {}", self.url());
        tokio::spawn(async move {
            // A held request keeps its connection open, which a graceful shutdown would wait
            // for; the task is dropped with the runtime instead.
            let listener = RefusingListener::new(listener, self.refusal);
            let served = axum::serve(listener, with_peer_address(self.app.clone()))
                .with_graceful_shutdown(self.stop.clone().cancelled_owned())
                .into_future()
                .await;
            if let Err(error) = served {
                tracing::error!("serving {} failed: {error}", self.url());
                self.fail(&error.to_string());
            }
        });
    }

    /// An address may be bound only later than the server starts: it appears when the network
    /// comes up, after the user logs in or on another network. The failure is logged again only
    /// when its reason changes.
    async fn bind_until_it_works(self, first_reason: String) {
        self.warn_unbound(&first_reason);
        let mut logged = first_reason;
        loop {
            tokio::select! {
                () = self.stop.cancelled() => return,
                () = tokio::time::sleep(LISTEN_RETRY) => {}
            }
            match bind(self.address, self.port) {
                Ok(listener) => return self.serve(listener),
                Err(error) => {
                    let reason = error.to_string();
                    self.fail(&reason);
                    if reason != logged {
                        self.warn_unbound(&reason);
                        logged = reason;
                    }
                }
            }
        }
    }
}
