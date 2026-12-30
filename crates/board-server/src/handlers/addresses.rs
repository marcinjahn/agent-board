use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};

use board_core::listen::{AddressClass, ListenAddresses};
use board_core::local_name::LocalName;
use serde_json::{Map, Value, json};

use crate::addresses::{AddressState, is_listening};
use crate::name_check::NameCheckOutcome;
use crate::name_check::schedule::NameCheckStatus;
use crate::state::AppState;

const REFUSED_PUBLIC_ADDRESS: &str = "not served, public address";

/// The addresses the board is reachable at: loopback, every configured listen address with
/// whether it is listening, the local name when the machine has private addresses to answer it
/// with (with the outcome of the name check), and every other configured host name. An entry that
/// is an IP address carries its class, and only a private address gets a link. A public listen
/// address the refusal refuses is reported as not served, even next to a wildcard that would
/// cover it.
///
/// An entry that a phone can be pointed at, which is none of loopback, a wildcard, a public or an
/// unserved address, says where its QR code is; one of them is marked as the phone link: the local
/// name once the name check has passed, otherwise the first private listen address, otherwise the
/// first tailnet one. The reply also says whether the refusal is lifted and whether a wildcard is
/// configured. It reads nothing the board lock guards.
pub(crate) fn get(app: &AppState) -> Value {
    let listen = &app.config.listen;
    let entries: Vec<Value> = entries(app).iter().map(Entry::to_json).collect();
    json!({
        "addresses": entries,
        "publicAddressesAllowed": listen.refusal().is_lifted(),
        "wildcardConfigured": listen.wildcard_configured(),
    })
}

/// An address a phone can be pointed at, with the link the QR code encodes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PhoneLink {
    pub address: String,
    pub url: String,
}

/// The addresses that carry a QR code in the reply of [`get`], in the order of the reply.
pub(crate) fn phone_links(app: &AppState) -> Vec<PhoneLink> {
    entries(app)
        .into_iter()
        .filter(|entry| entry.qr_code)
        .filter_map(|entry| {
            Some(PhoneLink {
                url: entry.url?,
                address: entry.address,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Loopback,
    ListenAddress,
    HostName,
}

impl Kind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Loopback => "loopback",
            Self::ListenAddress => "listen address",
            Self::HostName => "host name",
        }
    }
}

/// One reported address.
#[derive(Debug)]
struct Entry {
    address: String,
    kind: Kind,
    class: Option<AddressClass>,
    url: Option<String>,
    listening: Option<bool>,
    problem: Option<String>,
    name_check: Option<NameCheckStatus>,
    qr_code: bool,
    phone_link: bool,
}

impl Entry {
    fn new(address: impl Into<String>, kind: Kind) -> Self {
        Self {
            address: address.into(),
            kind,
            class: None,
            url: None,
            listening: None,
            problem: None,
            name_check: None,
            qr_code: false,
            phone_link: false,
        }
    }

    /// An entry for the IP address `address`, with its class and, only for a private one, its
    /// link.
    fn of_ip(address: IpAddr, kind: Kind, port: u16) -> Self {
        let mut entry = Self::new(address.to_string(), kind);
        let class = AddressClass::of(address);
        entry.class = Some(class);
        if class.is_private() {
            entry.url = Some(ListenAddresses::url(address, port));
        }
        entry
    }

    /// Offers a QR code when the entry has a link a phone could follow: loopback is the phone
    /// itself.
    fn offer_qr_code(&mut self, address: Option<IpAddr>) {
        let on_phone = address.is_some_and(|address| address.to_canonical().is_loopback());
        self.qr_code = self.url.is_some() && !on_phone;
    }

    fn to_json(&self) -> Value {
        let mut item = Map::new();
        item.insert("address".to_owned(), json!(self.address));
        item.insert("kind".to_owned(), json!(self.kind.as_str()));
        if let Some(class) = self.class {
            item.insert("class".to_owned(), json!(class.as_str()));
        }
        if let Some(url) = &self.url {
            item.insert("url".to_owned(), json!(url));
        }
        if let Some(listening) = self.listening {
            item.insert("listening".to_owned(), json!(listening));
        }
        if let Some(problem) = &self.problem {
            item.insert("problem".to_owned(), json!(problem));
        }
        if let Some(status) = self.name_check {
            item.insert("nameCheck".to_owned(), json!(status.as_str()));
        }
        if self.qr_code {
            item.insert("qrCode".to_owned(), json!(qr_code_path(&self.address)));
        }
        if self.phone_link {
            item.insert("phoneLink".to_owned(), json!(true));
        }
        Value::Object(item)
    }
}

/// The path, relative to the page, of the QR code of `address`.
fn qr_code_path(address: &str) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("address", address)
        .finish();
    format!("api/qr?{query}")
}

/// Every reported address in the order of the reply, with the phone link marked.
fn entries(app: &AppState) -> Vec<Entry> {
    let (port, listen) = (app.config.port, &app.config.listen);
    let states = app.listen_states.snapshot();

    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut first = Entry::of_ip(loopback, Kind::Loopback, port);
    first.listening = Some(true);
    let mut entries = vec![first];

    for &address in listen.addresses() {
        let mut item = if address.is_unspecified() {
            Entry::new(address.to_string(), Kind::ListenAddress)
        } else {
            Entry::of_ip(address, Kind::ListenAddress, port)
        };
        let listening = is_listening(listen, &states, address);
        item.listening = Some(listening);
        if listen.refusal().refuses(address) {
            item.problem = Some(REFUSED_PUBLIC_ADDRESS.to_owned());
        } else if let Some(problem) = failed_bind(listen, &states, address) {
            item.problem = Some(problem.to_owned());
        }
        if listening {
            item.offer_qr_code(Some(address));
        }
        entries.push(item);
    }

    let sources = app.name_check.sources(listen, &app.listen_states);
    let local_name = listen
        .local_name()
        .filter(|_| !sources.is_empty())
        .map(LocalName::name);
    if let Some(name) = &local_name {
        let mut item = Entry::new(name, Kind::HostName);
        item.url = Some(ListenAddresses::name_url(name, port));
        item.name_check = Some(app.name_check.status(&sources));
        item.offer_qr_code(None);
        entries.push(item);
    }

    for name in listen.host_names() {
        if local_name.as_ref() == Some(name) {
            continue;
        }
        let item = if let Ok(address) = name.parse::<IpAddr>() {
            let mut item = Entry::of_ip(address, Kind::HostName, port);
            item.offer_qr_code(Some(address));
            item
        } else {
            let mut item = Entry::new(name, Kind::HostName);
            item.url = Some(ListenAddresses::name_url(name, port));
            item.offer_qr_code(None);
            item
        };
        entries.push(item);
    }

    if let Some(chosen) = phone_link_of(&entries) {
        entries[chosen].phone_link = true;
    }
    entries
}

/// Why the socket that serves `address` is not listening, when the last attempt to bind it failed.
/// The primary socket is bound before the server starts, so it has no such problem.
fn failed_bind<'a>(
    listen: &ListenAddresses,
    states: &'a HashMap<IpAddr, AddressState>,
    address: IpAddr,
) -> Option<&'a str> {
    let socket = listen.served_by(address);
    match states.get(&socket) {
        Some(AddressState::Failed(problem)) if socket != listen.primary() => Some(problem),
        _ => None,
    }
}

/// The index of the entry to open on the phone by default.
fn phone_link_of(entries: &[Entry]) -> Option<usize> {
    let passed = NameCheckStatus::Done(NameCheckOutcome::Passed);
    if let Some(local_name) = entries
        .iter()
        .position(|entry| entry.name_check == Some(passed))
    {
        return Some(local_name);
    }
    [AddressClass::Private, AddressClass::Tailnet]
        .into_iter()
        .find_map(|class| {
            entries.iter().position(|entry| {
                entry.kind == Kind::ListenAddress && entry.qr_code && entry.class == Some(class)
            })
        })
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use board_core::config::{
        Config, PushSettings, StartSettings, TaskActivitySetting, UsageSettings,
    };
    use board_core::local_name::LocalName;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::name_check::{NameCheckSettings, NameCheckSources};

    fn app(addresses: &[&str], host_names: &[&str]) -> AppState {
        let listen = ListenAddresses::new(
            addresses
                .iter()
                .map(|address| address.parse().expect("an IP address literal"))
                .collect(),
            host_names.iter().map(|name| (*name).to_owned()).collect(),
        )
        .with_local_name(LocalName::from_host_name("workstation"));
        let config = Config {
            state_dir: std::env::temp_dir().join("board-handlers-addresses-unit-tests"),
            port: 47433,
            projects_dir: std::env::temp_dir()
                .join("board-handlers-addresses-unit-tests")
                .join("projects"),
            deploy_owners: std::collections::BTreeSet::new(),
            listen,
            control_sockets: None,
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(
                std::env::temp_dir()
                    .join("board-handlers-addresses-unit-tests")
                    .join("private"),
            )),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
        };
        let name_check = NameCheckSettings {
            destination: std::net::SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9),
            sources: NameCheckSources::Fixed(vec![Ipv4Addr::LOCALHOST]),
            ..NameCheckSettings::default()
        };
        AppState::new(config, CancellationToken::new(), name_check)
    }

    fn link(address: &str, url: &str) -> PhoneLink {
        PhoneLink {
            address: address.to_owned(),
            url: url.to_owned(),
        }
    }

    #[test]
    fn the_phone_links_are_the_entries_with_a_qr_code_in_the_order_of_the_reply() {
        let app = app(
            &["100.101.102.103", "192.168.1.20", "0.0.0.0", "203.0.113.5"],
            &["pc.lan", "192.168.1.9", "203.0.113.9", "127.0.0.9"],
        );
        for address in ["100.101.102.103", "192.168.1.20"] {
            app.listen_states.set(
                address.parse().expect("an address"),
                AddressState::Listening,
            );
        }

        let reply = get(&app);
        let with_qr_code: Vec<&str> = reply["addresses"]
            .as_array()
            .expect("a list")
            .iter()
            .filter(|entry| entry.get("qrCode").is_some())
            .map(|entry| entry["address"].as_str().expect("an address"))
            .collect();

        assert_eq!(
            with_qr_code,
            [
                "100.101.102.103",
                "192.168.1.20",
                "workstation.local",
                "pc.lan",
                "192.168.1.9"
            ]
        );
        assert_eq!(
            phone_links(&app),
            [
                link("100.101.102.103", "http://100.101.102.103:47433/"),
                link("192.168.1.20", "http://192.168.1.20:47433/"),
                link("workstation.local", "http://workstation.local:47433/"),
                link("pc.lan", "http://pc.lan:47433/"),
                link("192.168.1.9", "http://192.168.1.9:47433/"),
            ]
        );
    }
}
