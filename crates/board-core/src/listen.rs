//! Which sockets the server binds and which `Host` header values it accepts.
//!
//! The server always serves the loopback address `127.0.0.1`; the addresses and host names
//! configured here extend that to other machines on the network.
//!
//! Every address is classified as a private address, a tailnet address or a public address. The
//! public-address refusal keeps the server off public addresses unless it is lifted.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::local_name::LocalName;

/// What kind of network an IP address belongs to.
///
/// A tailnet address is a kind of private address. The board cannot tell a Tailscale address from
/// another user of the shared range `100.64.0.0/10` and does not try: every address in the shared
/// range, and in Tailscale's IPv6 range `fd7a:115c:a1e0::/48`, counts as a tailnet address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressClass {
    /// Loopback, link-local, RFC 1918 and unique-local addresses.
    Private,
    /// An address in the shared range `100.64.0.0/10` or in `fd7a:115c:a1e0::/48`.
    Tailnet,
    /// Every other address, including the unspecified, multicast and documentation addresses.
    Public,
}

impl AddressClass {
    /// Classifies `address`. An IPv4-mapped IPv6 address is classified as the IPv4 address it
    /// embeds.
    #[must_use]
    pub fn of(address: IpAddr) -> Self {
        match address {
            IpAddr::V4(address) => Self::of_ipv4(address),
            IpAddr::V6(address) => address
                .to_ipv4_mapped()
                .map_or_else(|| Self::of_ipv6(address), Self::of_ipv4),
        }
    }

    /// Whether the address is a private address or a tailnet address.
    #[must_use]
    pub fn is_private(self) -> bool {
        self != Self::Public
    }

    /// The name the server reports for this class: `private`, `tailnet` or `public`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Tailnet => "tailnet",
            Self::Public => "public",
        }
    }

    fn of_ipv4(address: Ipv4Addr) -> Self {
        let [first, second, ..] = address.octets();
        if first == 100 && second & 0b1100_0000 == 0b0100_0000 {
            Self::Tailnet
        } else if address.is_loopback() || address.is_private() || address.is_link_local() {
            Self::Private
        } else {
            Self::Public
        }
    }

    fn of_ipv6(address: Ipv6Addr) -> Self {
        if address.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0] {
            Self::Tailnet
        } else if address.is_loopback()
            || address.is_unicast_link_local()
            || address.is_unique_local()
        {
            Self::Private
        } else {
            Self::Public
        }
    }
}

/// Whether the server refuses to listen on public addresses.
///
/// The public-address refusal is on unless it is lifted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PublicAddressRefusal {
    lifted: bool,
}

impl PublicAddressRefusal {
    /// Whether the public-address refusal is lifted.
    #[must_use]
    pub fn is_lifted(self) -> bool {
        self.lifted
    }

    /// Whether the server must not listen on, or serve connections arriving on, `address`.
    ///
    /// Unspecified addresses (`0.0.0.0`, `::`) are wildcard bind targets and never refused
    /// themselves.
    #[must_use]
    pub fn refuses(self, address: IpAddr) -> bool {
        !self.lifted
            && !address.is_unspecified()
            && AddressClass::of(address) == AddressClass::Public
    }
}

/// The https address phones open the board at, which a proxy in front of the server serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsAddress {
    host: String,
    /// `None` for 443, which a browser leaves out.
    port: Option<u16>,
}

impl HttpsAddress {
    /// Wraps an already validated `host`, in lower case and with an IPv6 address in brackets.
    #[must_use]
    pub fn new(host: String, port: Option<u16>) -> Self {
        Self {
            host,
            port: port.filter(|&port| port != 443),
        }
    }

    /// `https://<host>[:port]/`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("https://{}/", self.authority())
    }

    fn authority(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }

    /// Whether `host`, the value of a `Host` header, is this address's authority. A proxy may
    /// write the default port out.
    fn is_named_by(&self, host: &str) -> bool {
        host.eq_ignore_ascii_case(&self.authority())
            || (self.port.is_none()
                && host
                    .strip_suffix(":443")
                    .is_some_and(|name| name.eq_ignore_ascii_case(&self.host)))
    }
}

/// The extra addresses to listen on and the extra host names to answer to, beyond loopback.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListenAddresses {
    addresses: Vec<IpAddr>,
    host_names: Vec<String>,
    local_name: Option<LocalName>,
    https_address: Option<HttpsAddress>,
    refusal: PublicAddressRefusal,
}

impl ListenAddresses {
    /// Wraps already validated, de-duplicated values: `addresses` without `127.0.0.1` and
    /// `host_names` in lower case.
    #[must_use]
    pub fn new(addresses: Vec<IpAddr>, host_names: Vec<String>) -> Self {
        Self {
            addresses,
            host_names,
            local_name: None,
            https_address: None,
            refusal: PublicAddressRefusal::default(),
        }
    }

    /// Sets the local name of this machine, whose `<host name>.local` and bare host name are then
    /// accepted as `Host` values.
    #[must_use]
    pub fn with_local_name(self, local_name: Option<LocalName>) -> Self {
        Self { local_name, ..self }
    }

    /// Sets the https address phones open, whose authority is then accepted as a `Host` value and
    /// as that of an `https` origin.
    #[must_use]
    pub fn with_https_address(self, https_address: Option<HttpsAddress>) -> Self {
        Self {
            https_address,
            ..self
        }
    }

    /// The https address phones open, if one is configured.
    #[must_use]
    pub fn https_address(&self) -> Option<&HttpsAddress> {
        self.https_address.as_ref()
    }

    /// Lifts the public-address refusal when `allowed`, or keeps it.
    #[must_use]
    pub fn allow_public_addresses(self, allowed: bool) -> Self {
        Self {
            refusal: PublicAddressRefusal { lifted: allowed },
            ..self
        }
    }

    /// Whether the server refuses to listen on public addresses.
    #[must_use]
    pub fn refusal(&self) -> PublicAddressRefusal {
        self.refusal
    }

    /// Whether `0.0.0.0` or `::` is among the configured addresses.
    #[must_use]
    pub fn wildcard_configured(&self) -> bool {
        self.binds_all_ipv4() || self.binds_all_ipv6()
    }

    /// The configured addresses that the public-address refusal refuses, in configured order.
    #[must_use]
    pub fn refused(&self) -> Vec<IpAddr> {
        self.addresses
            .iter()
            .copied()
            .filter(|&address| self.refusal.refuses(address))
            .collect()
    }

    /// The configured addresses, in configured order.
    #[must_use]
    pub fn addresses(&self) -> &[IpAddr] {
        &self.addresses
    }

    /// The configured host names, in configured order.
    #[must_use]
    pub fn host_names(&self) -> &[String] {
        &self.host_names
    }

    /// The local name of this machine, if it has one.
    #[must_use]
    pub fn local_name(&self) -> Option<&LocalName> {
        self.local_name.as_ref()
    }

    /// The address of the socket that must bind for the server to start.
    ///
    /// `0.0.0.0` already serves loopback, and Linux refuses to bind both it and `127.0.0.1` on one
    /// port, so it replaces the loopback socket whenever it is configured.
    #[must_use]
    pub fn primary(&self) -> IpAddr {
        if self.binds_all_ipv4() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        }
    }

    /// The configured addresses that need a socket of their own besides [`Self::primary`], in
    /// configured order. Addresses the public-address refusal refuses are left out.
    #[must_use]
    pub fn extra(&self) -> Vec<IpAddr> {
        self.addresses
            .iter()
            .copied()
            .filter(|&address| address != IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .filter(|&address| !self.covers(address))
            .filter(|&address| !self.refusal.refuses(address))
            .collect()
    }

    /// Whether `address` is served through another socket without one of its own.
    #[must_use]
    pub fn covers(&self, address: IpAddr) -> bool {
        self.served_by(address) != address
    }

    /// The address of the socket that serves the configured `address`.
    ///
    /// `0.0.0.0` serves every other IPv4 address and `::` every other IPv6 address, because
    /// Linux refuses a specific listener next to the wildcard of its family on the same port.
    /// Neither wildcard serves the other family. Every other address is served by its own
    /// socket.
    #[must_use]
    pub fn served_by(&self, address: IpAddr) -> IpAddr {
        match address {
            IpAddr::V4(_) if self.binds_all_ipv4() => self.primary(),
            IpAddr::V6(address) if self.binds_all_ipv6() && !address.is_unspecified() => {
                IpAddr::V6(Ipv6Addr::UNSPECIFIED)
            }
            _ => address,
        }
    }

    /// Whether `host`, the raw value of a `Host` header, names this server on `port`.
    ///
    /// Names (`localhost`, the configured host names and the local name) match in any letter
    /// case; addresses and the port match exactly. A value without the port is accepted only for a
    /// configured host name that is neither an IP address nor `localhost`, as a proxy on the
    /// default port of its scheme passes it on. Unspecified addresses (`0.0.0.0`, `::`) are bind
    /// targets, never host names. The authority of the https address is accepted whatever its port.
    #[must_use]
    pub fn accepts_host(&self, host: &[u8], port: u16) -> bool {
        let Ok(host) = std::str::from_utf8(host) else {
            return false;
        };
        if self
            .https_address
            .as_ref()
            .is_some_and(|address| address.is_named_by(host))
        {
            return true;
        }
        let Some((name, host_port)) = host.rsplit_once(':') else {
            return self.is_configured_name(host);
        };
        host_port == port.to_string()
            && (self.is_address_of_board(name) || self.is_name_of_board(name))
    }

    /// Whether `host`, the raw value of a `Host` header, names loopback on `port`: `127.0.0.1`,
    /// `[::1]`, or `localhost` in any letter case, whatever the configuration lists.
    #[must_use]
    pub fn names_loopback(host: &[u8], port: u16) -> bool {
        let Ok(host) = std::str::from_utf8(host) else {
            return false;
        };
        host.rsplit_once(':').is_some_and(|(name, host_port)| {
            host_port == port.to_string()
                && (name == "127.0.0.1"
                    || name == "[::1]"
                    || name.eq_ignore_ascii_case("localhost"))
        })
    }

    /// Whether `origin`, the raw value of an `Origin` header, is this server on `port`.
    ///
    /// Only the bare `http://<authority>` and `https://<authority>` forms are accepted: no user
    /// information, path, query, fragment or trailing `/`.
    ///
    /// An `http` authority without a port stands for port 80, and the authority must then pass
    /// [`accepts_host`](Self::accepts_host), so both guards accept the same names.
    ///
    /// The server itself speaks plain HTTP, so an `https` origin is that of a proxy in front of
    /// it: the authority must be that of the https address, or a configured host name that is
    /// neither an IP address nor `localhost`, with `port` or without a port.
    #[must_use]
    pub fn accepts_origin(&self, origin: &[u8], port: u16) -> bool {
        if let Some(authority) = authority_of(origin, b"http://") {
            self.accepts_http_authority(authority, port)
        } else {
            self.accepts_https_origin(origin, port)
        }
    }

    /// Whether `origin` is that of a proxy in front of this server on `port`: an `https` origin at
    /// the https address or a configured host name, as [`accepts_origin`](Self::accepts_origin)
    /// takes it. Loopback, an address and the local name are so only as the https address.
    #[must_use]
    pub fn accepts_https_origin(&self, origin: &[u8], port: u16) -> bool {
        authority_of(origin, b"https://")
            .is_some_and(|authority| self.accepts_https_authority(authority, port))
    }

    fn accepts_http_authority(&self, authority: &str, port: u16) -> bool {
        let has_port = authority
            .rsplit_once(':')
            .is_some_and(|(_, last)| !last.ends_with(']'));
        if has_port {
            self.accepts_host(authority.as_bytes(), port)
        } else {
            self.accepts_host(format!("{authority}:80").as_bytes(), port)
        }
    }

    fn accepts_https_authority(&self, authority: &str, port: u16) -> bool {
        if self
            .https_address
            .as_ref()
            .is_some_and(|address| address.authority().eq_ignore_ascii_case(authority))
        {
            return true;
        }
        match authority.rsplit_once(':') {
            // A browser leaves the default port out, so a written `443` is not from one.
            Some((name, origin_port)) => {
                origin_port != "443"
                    && origin_port == port.to_string()
                    && self.is_configured_name(name)
            }
            None => self.is_configured_name(authority),
        }
    }

    /// The URL of the board at `address`: `http://a.b.c.d:<port>/`, or `http://[v6]:<port>/`.
    #[must_use]
    pub fn url(address: IpAddr, port: u16) -> String {
        Self::name_url(&host_of(address), port)
    }

    /// The URL of the board at the host name `name`: `http://<name>:<port>/`.
    #[must_use]
    pub fn name_url(name: &str, port: u16) -> String {
        format!("http://{name}:{port}/")
    }

    fn is_address_of_board(&self, name: &str) -> bool {
        name == "127.0.0.1"
            || self
                .addresses
                .iter()
                .filter(|address| !address.is_unspecified())
                .any(|&address| host_of(address) == name)
    }

    fn is_name_of_board(&self, name: &str) -> bool {
        let local = self
            .local_name
            .iter()
            .flat_map(|local| [local.name(), local.host_name().to_owned()]);
        ["localhost".to_owned()]
            .into_iter()
            .chain(self.host_names.iter().cloned())
            .chain(local)
            .any(|known| known.eq_ignore_ascii_case(name))
    }

    /// Whether `name` is a configured host name that is neither an IP address nor `localhost`.
    fn is_configured_name(&self, name: &str) -> bool {
        is_proxy_name(name)
            && self
                .host_names
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
    }

    fn binds_all_ipv4(&self) -> bool {
        self.addresses.contains(&IpAddr::V4(Ipv4Addr::UNSPECIFIED))
    }

    fn binds_all_ipv6(&self) -> bool {
        self.addresses.contains(&IpAddr::V6(Ipv6Addr::UNSPECIFIED))
    }
}

/// Whether a proxy can serve the board under `name`: it is neither an IP address nor `localhost`.
#[must_use]
pub fn is_proxy_name(name: &str) -> bool {
    !name.eq_ignore_ascii_case("localhost") && name.parse::<IpAddr>().is_err()
}

/// The authority of `origin`, if the origin is `scheme` followed by an ASCII authority and nothing
/// else.
fn authority_of<'a>(origin: &'a [u8], scheme: &[u8]) -> Option<&'a str> {
    origin
        .strip_prefix(scheme)
        .filter(|authority| authority.is_ascii())
        .and_then(|authority| std::str::from_utf8(authority).ok())
        .filter(|authority| !authority.contains(['@', '/', '?', '#']))
}

/// An address as it is written in a URL or a `Host` header; IPv6 goes in brackets.
fn host_of(address: IpAddr) -> String {
    match address {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => format!("[{address}]"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an IP address literal")
    }

    fn listening(addresses: &[&str], host_names: &[&str]) -> ListenAddresses {
        ListenAddresses::new(
            addresses.iter().map(|address| ip(address)).collect(),
            host_names.iter().map(|name| (*name).to_owned()).collect(),
        )
    }

    #[test]
    fn the_authority_of_the_https_address_is_accepted() {
        let at = |port| {
            ListenAddresses::default()
                .with_https_address(Some(HttpsAddress::new("desk.example".to_owned(), port)))
        };

        for host in [&b"desk.example"[..], b"Desk.Example", b"desk.example:443"] {
            assert!(at(None).accepts_host(host, 7433), "{host:?}");
        }
        for host in [&b"desk.example:8443"[..], b"other.example", b""] {
            assert!(!at(None).accepts_host(host, 7433), "{host:?}");
        }
        assert!(at(Some(8443)).accepts_host(b"desk.example:8443", 7433));
        for host in [
            &b"desk.example"[..],
            b"desk.example:443",
            b"desk.example:8444",
        ] {
            assert!(!at(Some(8443)).accepts_host(host, 7433), "{host:?}");
        }
        assert!(at(None).accepts_origin(b"https://desk.example", 7433));
        assert!(!at(None).accepts_origin(b"https://desk.example:8443", 7433));
        assert!(at(Some(8443)).accepts_origin(b"https://desk.example:8443", 7433));
        assert!(!at(Some(8443)).accepts_origin(b"https://desk.example", 7433));
        assert!(!ListenAddresses::default().accepts_host(b"desk.example", 7433));
    }

    #[test]
    fn nothing_configured_binds_loopback_only() {
        let listen = ListenAddresses::default();
        assert_eq!(listen.primary(), ip("127.0.0.1"));
        assert_eq!(listen.extra(), [] as [IpAddr; 0]);
        assert!(!listen.covers(ip("192.168.1.5")));
        assert!(!listen.covers(ip("::1")));
        assert_eq!(listen.addresses(), [] as [IpAddr; 0]);
        assert_eq!(listen.host_names(), [] as [String; 0]);
    }

    #[test]
    fn a_specific_ipv4_address_gets_a_socket_next_to_loopback() {
        let listen = listening(&["192.168.1.5", "10.0.0.2"], &[]);
        assert_eq!(listen.primary(), ip("127.0.0.1"));
        assert_eq!(listen.extra(), [ip("192.168.1.5"), ip("10.0.0.2")]);
        assert!(!listen.covers(ip("192.168.1.5")));
    }

    #[test]
    fn all_ipv4_interfaces_replace_loopback_and_cover_other_ipv4_addresses() {
        let listen = listening(&["192.168.1.5", "0.0.0.0", "fd00::5", "10.0.0.2"], &[]);
        assert_eq!(listen.primary(), ip("0.0.0.0"));
        assert_eq!(listen.extra(), [ip("fd00::5")]);
        assert!(listen.covers(ip("192.168.1.5")));
        assert!(listen.covers(ip("10.0.0.2")));
        assert!(!listen.covers(ip("fd00::5")));
        assert_eq!(
            listen.addresses(),
            [
                ip("192.168.1.5"),
                ip("0.0.0.0"),
                ip("fd00::5"),
                ip("10.0.0.2")
            ]
        );
    }

    #[test]
    fn all_ipv6_interfaces_get_a_socket_and_leave_loopback_alone() {
        let listen = listening(&["::"], &[]);
        assert_eq!(listen.primary(), ip("127.0.0.1"));
        assert_eq!(listen.extra(), [ip("::")]);
        assert!(!listen.covers(ip("::")));
        assert!(!listen.covers(ip("192.168.1.5")));
    }

    #[test]
    fn all_ipv6_interfaces_cover_the_other_ipv6_addresses_in_either_order() {
        for addresses in [["fd00::5", "::"], ["::", "fd00::5"]] {
            let listen = listening(&addresses, &[]);
            assert_eq!(listen.primary(), ip("127.0.0.1"));
            assert_eq!(listen.extra(), [ip("::")]);
            assert!(listen.covers(ip("fd00::5")));
            assert!(!listen.covers(ip("::")));
            assert_eq!(listen.served_by(ip("fd00::5")), ip("::"));
            assert_eq!(listen.served_by(ip("::")), ip("::"));
        }
    }

    #[test]
    fn each_wildcard_covers_only_its_own_family() {
        let listen = listening(&["0.0.0.0", "192.168.1.5", "::", "fd00::5"], &[]);
        assert_eq!(listen.primary(), ip("0.0.0.0"));
        assert_eq!(listen.extra(), [ip("::")]);
        assert_eq!(listen.served_by(ip("192.168.1.5")), ip("0.0.0.0"));
        assert_eq!(listen.served_by(ip("0.0.0.0")), ip("0.0.0.0"));
        assert_eq!(listen.served_by(ip("fd00::5")), ip("::"));

        let ipv6_only = listening(&["::", "192.168.1.5"], &[]);
        assert_eq!(ipv6_only.extra(), [ip("::"), ip("192.168.1.5")]);
        assert_eq!(ipv6_only.served_by(ip("192.168.1.5")), ip("192.168.1.5"));

        let ipv4_only = listening(&["0.0.0.0", "fd00::5"], &[]);
        assert_eq!(ipv4_only.served_by(ip("fd00::5")), ip("fd00::5"));
    }

    #[test]
    fn the_loopback_names_are_accepted_with_the_port_only() {
        let listen = ListenAddresses::default();
        assert!(listen.accepts_host(b"127.0.0.1:7433", 7433));
        assert!(listen.accepts_host(b"localhost:7433", 7433));
        assert!(!listen.accepts_host(b"127.0.0.1", 7433));
        assert!(!listen.accepts_host(b"localhost", 7433));
        assert!(!listen.accepts_host(b"", 7433));
    }

    #[test]
    fn a_wrong_port_is_refused() {
        let listen = listening(&["192.168.1.5"], &["board.lan"]);
        for host in [
            &b"127.0.0.1:7434"[..],
            b"localhost:80",
            b"192.168.1.5:7434",
            b"board.lan:7434",
        ] {
            assert!(!listen.accepts_host(host, 7433), "{host:?}");
        }
    }

    #[test]
    fn configured_addresses_are_accepted() {
        let listen = listening(&["192.168.1.5", "fd00::5"], &[]);
        assert!(listen.accepts_host(b"192.168.1.5:7433", 7433));
        assert!(listen.accepts_host(b"[fd00::5]:7433", 7433));
        assert!(!listen.accepts_host(b"fd00::5:7433", 7433));
        assert!(!listen.accepts_host(b"192.168.1.6:7433", 7433));
        assert!(!listen.accepts_host(b"192.168.1.5", 7433));
    }

    #[test]
    fn ipv6_hosts_are_written_in_the_compressed_form() {
        let listen = listening(&["fd00:0:0:0:0:0:0:5"], &[]);
        assert!(listen.accepts_host(b"[fd00::5]:7433", 7433));
    }

    #[test]
    fn unspecified_addresses_are_not_host_names() {
        let listen = listening(&["0.0.0.0", "::"], &[]);
        for host in [
            &b"0.0.0.0:7433"[..],
            b"[::]:7433",
            b":::7433",
            b"[::0]:7433",
        ] {
            assert!(!listen.accepts_host(host, 7433), "{host:?}");
        }
        assert!(listen.accepts_host(b"localhost:7433", 7433));
    }

    #[test]
    fn host_names_are_matched_in_any_letter_case() {
        let listen = listening(&[], &["board.lan", "laptop"]);
        assert!(listen.accepts_host(b"board.lan:7433", 7433));
        assert!(listen.accepts_host(b"laptop:7433", 7433));
        assert!(listen.accepts_host(b"BOARD.LAN:7433", 7433));
        assert!(listen.accepts_host(b"Board.lan:7433", 7433));
        assert!(listen.accepts_host(b"LOCALHOST:7433", 7433));
        assert!(!listen.accepts_host(b"other.lan:7433", 7433));
        assert!(!listen.accepts_host(b"board.lan:7433 ", 7433));
        assert!(!listen.accepts_host(b" board.lan:7433", 7433));
    }

    fn behind_a_proxy() -> ListenAddresses {
        listening(
            &["192.168.1.5", "fd00::5"],
            &["board.lan", "192.168.1.9", "localhost"],
        )
        .with_local_name(LocalName::from_host_name("mypc"))
    }

    #[test]
    fn only_a_configured_name_is_accepted_as_a_host_without_the_port() {
        let listen = behind_a_proxy();
        for host in [&b"board.lan"[..], b"BOARD.LAN", b"Board.Lan"] {
            assert!(listen.accepts_host(host, 7433), "{host:?}");
        }
        for host in [
            &b"192.168.1.9"[..],
            b"localhost",
            b"LOCALHOST",
            b"127.0.0.1",
            b"192.168.1.5",
            b"[fd00::5]",
            b"other.lan",
            b"mypc.local",
            b"mypc",
            b"board.lan:",
            b"board.lan ",
            b" board.lan",
        ] {
            assert!(!listen.accepts_host(host, 7433), "{host:?}");
        }
    }

    #[test]
    fn addresses_are_matched_exactly() {
        let listen = listening(&["fd00::1"], &[]);
        assert!(listen.accepts_host(b"[fd00::1]:7433", 7433));
        assert!(!listen.accepts_host(b"[FD00::1]:7433", 7433));
    }

    #[test]
    fn a_non_utf8_host_is_refused() {
        let listen = listening(&[], &["board.lan"]);
        assert!(!listen.accepts_host(b"board.lan\xff:7433", 7433));
        assert!(!listen.accepts_host(b"\xff:7433", 7433));
    }

    #[test]
    fn the_local_name_and_the_bare_host_name_are_accepted_in_any_letter_case() {
        let listen =
            ListenAddresses::default().with_local_name(LocalName::from_host_name("workstation"));
        for host in [
            &b"workstation.local:7433"[..],
            b"WORKSTATION.Local:7433",
            b"workstation:7433",
            b"workstation:7433",
        ] {
            assert!(listen.accepts_host(host, 7433), "{host:?}");
        }
    }

    #[test]
    fn the_local_name_needs_the_port() {
        let listen =
            ListenAddresses::default().with_local_name(LocalName::from_host_name("workstation"));
        for host in [
            &b"workstation.local"[..],
            b"workstation",
            b"workstation.local:7434",
            b"workstation:7434",
            b"workstation.lan:7433",
            b"workstation.local:7433 ",
        ] {
            assert!(!listen.accepts_host(host, 7433), "{host:?}");
        }
    }

    #[test]
    fn without_a_local_name_neither_form_is_accepted() {
        let listen = ListenAddresses::default().with_local_name(None);
        assert_eq!(listen.local_name(), None);
        assert!(!listen.accepts_host(b"workstation.local:7433", 7433));
        assert!(!listen.accepts_host(b"workstation:7433", 7433));
        assert!(!ListenAddresses::default().accepts_host(b"workstation:7433", 7433));
    }

    #[test]
    fn a_configured_magic_dns_name_is_accepted_in_any_letter_case() {
        let listen = listening(&[], &["workstation.tail1234.ts.net"]);
        assert!(listen.accepts_host(b"workstation.tail1234.ts.net:7433", 7433));
        assert!(listen.accepts_host(b"workstation.TAIL1234.ts.net:7433", 7433));
    }

    #[test]
    fn a_trailing_space_is_refused() {
        let listen = ListenAddresses::default();
        assert!(!listen.accepts_host(b"localhost:7433 ", 7433));
        assert!(!listen.accepts_host(b"127.0.0.1:7433 ", 7433));
    }

    #[test]
    fn a_loopback_host_names_loopback_with_the_port() {
        for host in [
            &b"127.0.0.1:7433"[..],
            b"[::1]:7433",
            b"localhost:7433",
            b"LocalHost:7433",
        ] {
            assert!(ListenAddresses::names_loopback(host, 7433), "{host:?}");
        }
    }

    #[test]
    fn any_other_host_does_not_name_loopback() {
        for host in [
            &b""[..],
            b"127.0.0.1",
            b"[::1]",
            b"localhost",
            b"127.0.0.1:7434",
            b"localhost:80",
            b"127.0.0.1:7433 ",
            b"localhost:7433 ",
            b"127.0.0.2:7433",
            b"0.0.0.0:7433",
            b"[::]:7433",
            b"::1:7433",
            b"board.lan:7433",
            b"localhost\xff:7433",
            b"\xff:7433",
        ] {
            assert!(!ListenAddresses::names_loopback(host, 7433), "{host:?}");
        }
    }

    #[test]
    fn loopback_origins_are_accepted_with_the_port() {
        let listen = ListenAddresses::default();
        assert!(listen.accepts_origin(b"http://127.0.0.1:7433", 7433));
        assert!(listen.accepts_origin(b"http://localhost:7433", 7433));
    }

    #[test]
    fn an_ipv6_loopback_origin_follows_the_host_guard() {
        let listen = listening(&["::1"], &[]);
        assert!(listen.accepts_origin(b"http://[::1]:7433", 7433));
        assert!(!listen.accepts_origin(b"http://[::1]:7434", 7433));
        assert!(!listen.accepts_origin(b"http://[::1]", 7433));
        assert!(listen.accepts_origin(b"http://[::1]", 80));
        assert!(!listen.accepts_origin(b"http://::1:7433", 7433));
    }

    #[test]
    fn configured_host_names_are_accepted_as_origins_in_any_letter_case() {
        let listen = listening(&[], &["board.lan"]);
        assert!(listen.accepts_origin(b"http://board.lan:7433", 7433));
        assert!(listen.accepts_origin(b"http://BOARD.LAN:7433", 7433));
        assert!(!listen.accepts_origin(b"http://other.lan:7433", 7433));
    }

    #[test]
    fn the_local_name_is_accepted_as_an_origin_in_both_forms() {
        let listen =
            ListenAddresses::default().with_local_name(LocalName::from_host_name("workstation"));
        assert!(listen.accepts_origin(b"http://workstation.local:7433", 7433));
        assert!(listen.accepts_origin(b"http://workstation:7433", 7433));
        assert!(!listen.accepts_origin(b"http://workstation.lan:7433", 7433));
    }

    #[test]
    fn a_listen_address_is_accepted_as_an_origin() {
        let listen = listening(&["192.168.1.5"], &[]);
        assert!(listen.accepts_origin(b"http://192.168.1.5:7433", 7433));
        assert!(!listen.accepts_origin(b"http://192.168.1.6:7433", 7433));
    }

    #[test]
    fn a_foreign_origin_or_port_is_refused() {
        let listen = ListenAddresses::default();
        assert!(!listen.accepts_origin(b"http://example.com:7433", 7433));
        assert!(!listen.accepts_origin(b"http://localhost:7434", 7433));
        assert!(!listen.accepts_origin(b"http://localhost:", 7433));
    }

    #[test]
    fn an_origin_without_a_port_stands_for_port_80() {
        let listen = ListenAddresses::default();
        assert!(!listen.accepts_origin(b"http://localhost", 7433));
        assert!(listen.accepts_origin(b"http://localhost", 80));
        assert!(!listen.accepts_origin(b"http://localhost:80", 7433));
        assert!(listen.accepts_origin(b"http://localhost:80", 80));
    }

    #[test]
    fn an_http_origin_of_a_configured_name_without_a_port_stands_for_port_80() {
        let listen = listening(&[], &["board.lan"]);
        assert!(!listen.accepts_origin(b"http://board.lan", 7433));
        assert!(listen.accepts_origin(b"http://board.lan", 80));
    }

    #[test]
    fn an_https_origin_of_a_configured_name_is_accepted_with_the_port_or_none() {
        let listen = behind_a_proxy();
        for origin in [
            &b"https://board.lan:7433"[..],
            b"https://BOARD.LAN:7433",
            b"https://board.lan",
            b"https://Board.Lan",
        ] {
            assert!(listen.accepts_origin(origin, 7433), "{origin:?}");
        }
    }

    #[test]
    fn only_an_https_origin_of_a_configured_name_is_that_of_a_proxy() {
        let listen = listening(&["192.168.1.5"], &["board.lan", "localhost"]);
        for origin in ["https://board.lan", "https://BOARD.lan:7433"] {
            assert!(
                listen.accepts_https_origin(origin.as_bytes(), 7433),
                "{origin}"
            );
        }
        for origin in [
            "http://board.lan:7433",
            "https://pc.lan",
            "https://localhost",
            "https://127.0.0.1",
            "https://192.168.1.5",
            "https://[::1]",
            "https://board.lan/",
            "board.lan",
            "",
        ] {
            assert!(
                !listen.accepts_https_origin(origin.as_bytes(), 7433),
                "{origin}"
            );
        }
    }

    #[test]
    fn an_https_origin_of_anything_else_is_refused() {
        let listen = behind_a_proxy();
        for origin in [
            &b"https://board.lan:7434"[..],
            b"https://board.lan:443",
            b"https://other.lan:7433",
            b"https://other.lan",
            b"https://localhost:7433",
            b"https://localhost",
            b"https://127.0.0.1:7433",
            b"https://127.0.0.1",
            b"https://192.168.1.5:7433",
            b"https://[fd00::5]:7433",
            b"https://192.168.1.9:7433",
            b"https://192.168.1.9",
            b"https://mypc.local:7433",
            b"https://mypc:7433",
        ] {
            assert!(!listen.accepts_origin(origin, 7433), "{origin:?}");
        }
    }

    #[test]
    fn the_default_https_port_is_never_written_in_an_origin() {
        let listen = listening(&[], &["board.lan"]);
        assert!(listen.accepts_origin(b"https://board.lan", 443));
        assert!(!listen.accepts_origin(b"https://board.lan:443", 443));
    }

    #[test]
    fn an_https_origin_in_any_other_form_is_refused() {
        let listen = listening(&[], &["board.lan"]);
        for origin in [
            &b"HTTPS://board.lan:7433"[..],
            b"wss://board.lan:7433",
            b"board.lan:7433",
            b"https://",
            b"https://board.lan:",
            b"https://board.lan:7433/",
            b"https://board.lan/",
            b"https://board.lan:7433/board",
            b"https://board.lan:7433?x=1",
            b"https://board.lan:7433#top",
            b"https://user@board.lan:7433",
            b"https://user@board.lan",
            b"https://user:pass@board.lan:7433",
            b"https://example.com@board.lan:7433",
            b"https://board.lan:7433 ",
            b"https://board.lan ",
            b"https://board.lan:7433\xff",
            "https://board.lan\u{142}:7433".as_bytes(),
        ] {
            assert!(!listen.accepts_origin(origin, 7433), "{origin:?}");
        }
    }

    #[test]
    fn a_loopback_origin_is_accepted_only_in_the_plain_http_form() {
        let listen = ListenAddresses::default();
        for origin in [
            &b"https://localhost:7433"[..],
            b"HTTP://localhost:7433",
            b"ws://localhost:7433",
            b"null",
            b"",
            b"localhost:7433",
            b"http://",
            b"http://localhost:7433/",
            b"http://localhost:7433/board",
            b"http://localhost:7433?x=1",
            b"http://localhost:7433#top",
            b"http://user@localhost:7433",
            b"http://user:pass@localhost:7433",
            b"http://example.com@localhost:7433",
            b"http://localhost:7433 ",
            b"http://localhost:7433\xff",
            "http://localhost\u{142}:7433".as_bytes(),
        ] {
            assert!(!listen.accepts_origin(origin, 7433), "{origin:?}");
        }
    }

    #[test]
    fn urls_write_ipv4_plain_and_ipv6_in_brackets() {
        assert_eq!(
            ListenAddresses::url(ip("192.168.1.5"), 7433),
            "http://192.168.1.5:7433/"
        );
        assert_eq!(
            ListenAddresses::url(ip("fd00::5"), 8080),
            "http://[fd00::5]:8080/"
        );
    }

    #[test]
    fn name_urls_use_the_name_as_given() {
        assert_eq!(
            ListenAddresses::name_url("board.lan", 7433),
            "http://board.lan:7433/"
        );
    }

    fn class(text: &str) -> AddressClass {
        AddressClass::of(ip(text))
    }

    fn assert_class(expected: AddressClass, addresses: &[&str]) {
        for address in addresses {
            assert_eq!(class(address), expected, "{address}");
        }
    }

    #[test]
    fn ipv4_private_ranges_end_where_they_should() {
        use AddressClass::{Private, Public};
        assert_class(
            Private,
            &[
                "127.0.0.0",
                "127.0.0.1",
                "127.255.255.255",
                "10.0.0.0",
                "10.255.255.255",
                "172.16.0.0",
                "172.31.255.255",
                "192.168.0.0",
                "192.168.255.255",
                "169.254.0.0",
                "169.254.255.255",
            ],
        );
        assert_class(
            Public,
            &[
                "126.255.255.255",
                "128.0.0.0",
                "9.255.255.255",
                "11.0.0.0",
                "172.15.255.255",
                "172.32.0.0",
                "192.167.255.255",
                "192.169.0.0",
                "169.253.255.255",
                "169.255.0.0",
            ],
        );
    }

    #[test]
    fn the_ipv4_shared_range_is_a_tailnet() {
        assert_class(
            AddressClass::Tailnet,
            &["100.64.0.0", "100.101.102.103", "100.127.255.255"],
        );
        assert_class(AddressClass::Public, &["100.63.255.255", "100.128.0.0"]);
    }

    #[test]
    fn ipv6_private_ranges_end_where_they_should() {
        use AddressClass::{Private, Public};
        assert_class(
            Private,
            &[
                "::1",
                "fc00::",
                "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
                "fd00::5",
                "fe80::",
                "febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            ],
        );
        assert_class(
            Public,
            &[
                "fbff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
                "fe00::",
                "fec0::",
            ],
        );
    }

    #[test]
    fn the_ipv6_tailnet_range_is_inside_unique_local() {
        assert_class(
            AddressClass::Tailnet,
            &[
                "fd7a:115c:a1e0::",
                "fd7a:115c:a1e0:ab12:4843:cd96:6258:b240",
                "fd7a:115c:a1e0:ffff:ffff:ffff:ffff:ffff",
            ],
        );
        assert_class(
            AddressClass::Private,
            &[
                "fd7a:115c:a1df:ffff:ffff:ffff:ffff:ffff",
                "fd7a:115c:a1e1::",
                "fd7a:115d:a1e0::",
                "fd7b:115c:a1e0::",
            ],
        );
    }

    #[test]
    fn tailscale_addresses_are_tailnet_addresses() {
        assert_class(
            AddressClass::Tailnet,
            &["100.101.102.103", "fd7a:115c:a1e0:ab12:4843:cd96:6258:b240"],
        );
    }

    #[test]
    fn an_ipv4_mapped_address_is_classified_as_the_ipv4_address_it_embeds() {
        assert_class(
            AddressClass::Private,
            &["::ffff:192.168.1.5", "::ffff:127.0.0.1"],
        );
        assert_class(AddressClass::Tailnet, &["::ffff:100.64.0.1"]);
        assert_class(AddressClass::Public, &["::ffff:8.8.8.8", "::ffff:0.0.0.0"]);
    }

    #[test]
    fn globally_routable_addresses_are_public() {
        assert_class(
            AddressClass::Public,
            &[
                "8.8.8.8",
                "1.1.1.1",
                "2606:4700:4700::1111",
                "2a00:1450:4001::1",
            ],
        );
    }

    #[test]
    fn special_purpose_addresses_are_public() {
        assert_class(
            AddressClass::Public,
            &[
                "0.0.0.0",
                "0.1.2.3",
                "::",
                "224.0.0.1",
                "239.255.255.255",
                "255.255.255.255",
                "ff02::1",
                "192.0.2.1",
                "198.51.100.1",
                "203.0.113.5",
                "2001:db8::1",
                "64:ff9b::808:808",
                "2002:c000:204::1",
                "2001::1",
                "::192.168.1.5",
            ],
        );
    }

    #[test]
    fn classes_are_named_and_tailnets_count_as_private() {
        assert_eq!(AddressClass::Private.as_str(), "private");
        assert_eq!(AddressClass::Tailnet.as_str(), "tailnet");
        assert_eq!(AddressClass::Public.as_str(), "public");
        assert!(AddressClass::Private.is_private());
        assert!(AddressClass::Tailnet.is_private());
        assert!(!AddressClass::Public.is_private());
    }

    #[test]
    fn the_refusal_refuses_public_addresses_only() {
        let refusal = ListenAddresses::default().refusal();
        assert!(!refusal.is_lifted());
        for public in [
            "8.8.8.8",
            "203.0.113.5",
            "2a00:1450:4001::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(refusal.refuses(ip(public)), "{public}");
        }
        for allowed in [
            "127.0.0.1",
            "192.168.1.5",
            "100.64.0.1",
            "fd7a:115c:a1e0::1",
            "fd00::5",
            "::1",
            "fe80::1",
            "0.0.0.0",
            "::",
        ] {
            assert!(!refusal.refuses(ip(allowed)), "{allowed}");
        }
    }

    #[test]
    fn a_lifted_refusal_refuses_nothing() {
        let refusal = ListenAddresses::default()
            .allow_public_addresses(true)
            .refusal();
        assert!(refusal.is_lifted());
        for address in [
            "8.8.8.8",
            "203.0.113.5",
            "2a00:1450:4001::1",
            "0.0.0.0",
            "::",
        ] {
            assert!(!refusal.refuses(ip(address)), "{address}");
        }
    }

    #[test]
    fn the_refusal_is_on_by_default_and_can_be_switched_back() {
        assert!(!ListenAddresses::default().refusal().is_lifted());
        assert!(!listening(&[], &[]).refusal().is_lifted());
        let lifted = listening(&[], &[]).allow_public_addresses(true);
        assert!(lifted.refusal().is_lifted());
        assert!(!lifted.allow_public_addresses(false).refusal().is_lifted());
    }

    #[test]
    fn a_public_address_gets_no_socket_unless_the_refusal_is_lifted() {
        let addresses = [
            "192.168.1.5",
            "203.0.113.5",
            "100.64.0.1",
            "fd7a:115c:a1e0::1",
        ];
        let refusing = listening(&addresses, &[]);
        assert_eq!(
            refusing.extra(),
            [ip("192.168.1.5"), ip("100.64.0.1"), ip("fd7a:115c:a1e0::1")]
        );

        let lifted = refusing.allow_public_addresses(true);
        assert_eq!(
            lifted.extra(),
            [
                ip("192.168.1.5"),
                ip("203.0.113.5"),
                ip("100.64.0.1"),
                ip("fd7a:115c:a1e0::1")
            ]
        );
    }

    #[test]
    fn a_refused_address_is_still_configured_and_accepted_as_a_host() {
        let listen = listening(&["203.0.113.5"], &[]);
        assert_eq!(listen.addresses(), [ip("203.0.113.5")]);
        assert!(listen.accepts_host(b"203.0.113.5:7433", 7433));
        assert_eq!(listen.primary(), ip("127.0.0.1"));
        assert_eq!(listen.served_by(ip("203.0.113.5")), ip("203.0.113.5"));
    }

    #[test]
    fn refused_lists_exactly_the_refused_addresses_in_configured_order() {
        let listen = listening(
            &[
                "2a00:1450:4001::1",
                "192.168.1.5",
                "0.0.0.0",
                "203.0.113.5",
                "::",
                "100.64.0.1",
            ],
            &[],
        );
        assert_eq!(
            listen.refused(),
            [ip("2a00:1450:4001::1"), ip("203.0.113.5")]
        );
        assert_eq!(
            listen.allow_public_addresses(true).refused(),
            [] as [IpAddr; 0]
        );
        assert_eq!(ListenAddresses::default().refused(), [] as [IpAddr; 0]);
    }

    #[test]
    fn a_wildcard_is_configured_when_either_is_listed() {
        assert!(!ListenAddresses::default().wildcard_configured());
        assert!(!listening(&["192.168.1.5", "fd00::5"], &[]).wildcard_configured());
        assert!(listening(&["0.0.0.0"], &[]).wildcard_configured());
        assert!(listening(&["192.168.1.5", "::"], &[]).wildcard_configured());
    }
}
