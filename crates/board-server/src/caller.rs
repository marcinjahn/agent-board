//! Who a request comes from.

use std::net::{IpAddr, SocketAddr};

use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, HeaderName};
use axum::http::header::{FORWARDED, HOST};
use axum::http::request::Parts;
use board_core::listen::ListenAddresses;

/// The sender of a request.
///
/// A request comes from this machine only if its peer is loopback and nothing in it shows that a
/// proxy passed it on. Both signs are asked for, because a proxy may be set not to add headers,
/// and a client chooses its own `Host`.
#[derive(Debug, Clone)]
pub(crate) struct Caller {
    address: Option<IpAddr>,
    on_this_machine: bool,
    forwarded_for: Vec<Option<IpAddr>>,
}

impl Caller {
    /// The sender of the request with `parts`, to the board on `port`.
    pub fn of(parts: &Parts, port: u16) -> Self {
        let address = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(address)| address.ip());
        let loopback_peer = address.is_some_and(|address| address.to_canonical().is_loopback());
        let mut hosts = parts.headers.get_all(HOST).iter();
        let loopback_host = matches!(
            (hosts.next(), hosts.next()),
            (Some(host), None) if ListenAddresses::names_loopback(host.as_bytes(), port)
        );
        let forwarded = parts.headers.keys().any(tells_of_a_proxy);
        Self {
            address,
            on_this_machine: loopback_peer && loopback_host && !forwarded,
            forwarded_for: forwarded_for(&parts.headers),
        }
    }

    /// The peer's address, if it is known.
    pub const fn address(&self) -> Option<IpAddr> {
        self.address
    }

    pub const fn is_this_machine(&self) -> bool {
        self.on_this_machine
    }

    /// Every address every `X-Forwarded-For` header names, `None` for one that cannot be read.
    /// The sender may have written any of them, so they may only be a reason to refuse.
    pub fn forwarded_for(&self) -> &[Option<IpAddr>] {
        &self.forwarded_for
    }
}

fn forwarded_for(headers: &HeaderMap) -> Vec<Option<IpAddr>> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .flat_map(|value| match value.to_str() {
            Ok(list) => list
                .split(',')
                .map(|address| address.trim().parse().ok())
                .collect(),
            Err(_) => vec![None],
        })
        .collect()
}

fn tells_of_a_proxy(name: &HeaderName) -> bool {
    let text = name.as_str();
    name == FORWARDED
        || text == "x-real-ip"
        || text.starts_with("x-forwarded-")
        || text.starts_with("tailscale-")
}

#[cfg(test)]
mod tests {
    use axum::http::Request;

    use super::*;

    const PORT: u16 = 7433;
    const LOOPBACK_HOST: (&str, &str) = ("Host", "127.0.0.1:7433");

    fn caller(peer: Option<&str>, headers: &[(&str, &str)]) -> Caller {
        let mut request = Request::builder();
        if let Some(peer) = peer {
            let peer = SocketAddr::new(peer.parse().unwrap(), 47434);
            request = request.extension(ConnectInfo(peer));
        }
        for &(name, value) in headers {
            request = request.header(name, value);
        }
        Caller::of(&request.body(()).unwrap().into_parts().0, PORT)
    }

    #[test]
    fn a_plain_request_of_a_loopback_peer_is_from_this_machine() {
        for host in ["127.0.0.1:7433", "[::1]:7433", "LocalHost:7433"] {
            let caller = caller(Some("127.0.0.1"), &[("Host", host)]);
            assert!(caller.is_this_machine(), "{host}");
        }
    }

    #[test]
    fn only_a_loopback_peer_is_this_machine() {
        for address in ["127.0.0.1", "127.0.0.2", "::1", "::ffff:127.0.0.1"] {
            let caller = caller(Some(address), &[LOOPBACK_HOST]);
            assert!(caller.is_this_machine(), "{address}");
            assert_eq!(caller.address(), Some(address.parse().unwrap()));
        }
        for address in ["::ffff:192.168.1.5", "192.168.1.5", "0.0.0.0", "::"] {
            let caller = caller(Some(address), &[LOOPBACK_HOST]);
            assert!(!caller.is_this_machine(), "{address}");
            assert_eq!(caller.address(), Some(address.parse().unwrap()));
        }
        let unknown = caller(None, &[LOOPBACK_HOST]);
        assert!(!unknown.is_this_machine());
        assert_eq!(unknown.address(), None);
    }

    #[test]
    fn a_header_a_proxy_adds_means_another_machine() {
        for name in [
            "Forwarded",
            "X-Real-IP",
            "X-Forwarded-For",
            "X-Forwarded-Host",
            "X-Forwarded-Proto",
            "X-Forwarded-Something",
            "Tailscale-User-Login",
            "Tailscale-Headers-Info",
        ] {
            for name in [
                name.to_owned(),
                name.to_ascii_lowercase(),
                name.to_ascii_uppercase(),
            ] {
                for value in ["127.0.0.1", ""] {
                    let caller = caller(Some("127.0.0.1"), &[LOOPBACK_HOST, (&name, value)]);
                    assert!(!caller.is_this_machine(), "{name}: {value:?}");
                }
            }
        }
    }

    #[test]
    fn a_request_without_exactly_one_loopback_host_is_not_from_this_machine() {
        let cases: [&[(&str, &str)]; 5] = [
            &[],
            &[LOOPBACK_HOST, ("Host", "localhost:7433")],
            &[("Host", "board.lan:7433")],
            &[("Host", "board.lan")],
            &[("Host", "192.168.1.5:7433")],
        ];
        for headers in cases {
            let caller = caller(Some("127.0.0.1"), headers);
            assert!(!caller.is_this_machine(), "{headers:?}");
        }
    }

    #[test]
    fn every_forwarded_address_of_every_header_is_kept() {
        let headers = [
            LOOPBACK_HOST,
            ("X-Forwarded-For", "192.0.2.7, 2001:db8::1"),
            ("X-Forwarded-For", "unknown"),
            ("X-Forwarded-For", ""),
        ];

        let caller = caller(Some("127.0.0.1"), &headers);

        assert_eq!(
            caller.forwarded_for(),
            [
                Some("192.0.2.7".parse().unwrap()),
                Some("2001:db8::1".parse().unwrap()),
                None,
                None,
            ]
        );
    }

    #[test]
    fn unrelated_headers_do_not_matter() {
        let headers = [
            LOOPBACK_HOST,
            ("Origin", "https://board.lan"),
            ("User-Agent", "made-up/1.0"),
        ];
        assert!(caller(Some("127.0.0.1"), &headers).is_this_machine());
    }
}
