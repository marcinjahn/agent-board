//! Which sockets the server binds and which `Host` header values it accepts.
//!
//! The server always serves the loopback address `127.0.0.1`; the addresses and host names
//! configured here extend that to other machines on the network.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The extra addresses to listen on and the extra host names to answer to, beyond loopback.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListenAddresses {
    addresses: Vec<IpAddr>,
    host_names: Vec<String>,
}

impl ListenAddresses {
    /// Wraps already validated, de-duplicated values: `addresses` without `127.0.0.1` and
    /// `host_names` in lower case.
    #[must_use]
    pub fn new(addresses: Vec<IpAddr>, host_names: Vec<String>) -> Self {
        Self {
            addresses,
            host_names,
        }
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
    /// configured order.
    #[must_use]
    pub fn extra(&self) -> Vec<IpAddr> {
        self.addresses
            .iter()
            .copied()
            .filter(|&address| address != IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .filter(|&address| !self.covers(address))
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
    /// The comparison is exact and case-sensitive, and a name without the port is not accepted.
    /// Unspecified addresses (`0.0.0.0`, `::`) are bind targets, never host names.
    #[must_use]
    pub fn accepts_host(&self, host: &[u8], port: u16) -> bool {
        let addresses = self
            .addresses
            .iter()
            .filter(|address| !address.is_unspecified())
            .map(|&address| host_of(address));
        let names = self.host_names.iter().cloned();
        ["127.0.0.1".to_owned(), "localhost".to_owned()]
            .into_iter()
            .chain(addresses)
            .chain(names)
            .any(|name| format!("{name}:{port}").as_bytes() == host)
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

    fn binds_all_ipv4(&self) -> bool {
        self.addresses.contains(&IpAddr::V4(Ipv4Addr::UNSPECIFIED))
    }

    fn binds_all_ipv6(&self) -> bool {
        self.addresses.contains(&IpAddr::V6(Ipv6Addr::UNSPECIFIED))
    }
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
    fn host_names_are_matched_exactly() {
        let listen = listening(&[], &["board.lan", "laptop"]);
        assert!(listen.accepts_host(b"board.lan:7433", 7433));
        assert!(listen.accepts_host(b"laptop:7433", 7433));
        assert!(!listen.accepts_host(b"board.lan", 7433));
        assert!(!listen.accepts_host(b"other.lan:7433", 7433));
        assert!(!listen.accepts_host(b"BOARD.LAN:7433", 7433));
        assert!(!listen.accepts_host(b"Board.lan:7433", 7433));
        assert!(!listen.accepts_host(b"board.lan:7433 ", 7433));
        assert!(!listen.accepts_host(b" board.lan:7433", 7433));
    }

    #[test]
    fn a_trailing_space_is_refused() {
        let listen = ListenAddresses::default();
        assert!(!listen.accepts_host(b"localhost:7433 ", 7433));
        assert!(!listen.accepts_host(b"127.0.0.1:7433 ", 7433));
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
}
