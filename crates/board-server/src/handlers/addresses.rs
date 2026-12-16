use std::net::{IpAddr, Ipv4Addr};

use board_core::listen::{AddressClass, ListenAddresses};
use serde_json::{Map, Value, json};

use crate::addresses::AddressState;
use crate::state::AppState;

const REFUSED_PUBLIC_ADDRESS: &str = "not served, public address";

/// The addresses the board is reachable at: loopback, every configured listen address with
/// whether it is listening, and every configured host name. An entry that is an IP address
/// carries its class, and only a private address gets a link. A public listen address the
/// refusal refuses is reported as not served, even next to a wildcard that would cover it. The
/// reply also says whether the refusal is lifted and whether a wildcard is configured. It reads
/// nothing the board lock guards.
pub(crate) fn get(app: &AppState) -> Value {
    let (port, listen) = (app.config.port, &app.config.listen);
    let states = app.listen_states.snapshot();

    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut item = entry(&loopback.to_string(), "loopback");
    describe_ip(&mut item, loopback, port);
    item.insert("listening".to_owned(), json!(true));
    let mut entries = vec![Value::Object(item)];

    for &address in listen.addresses() {
        let mut item = entry(&address.to_string(), "listen address");
        if !address.is_unspecified() {
            describe_ip(&mut item, address, port);
        }
        if listen.refusal().refuses(address) {
            item.insert("listening".to_owned(), json!(false));
            item.insert("problem".to_owned(), json!(REFUSED_PUBLIC_ADDRESS));
        } else {
            let socket = listen.served_by(address);
            let primary = socket == listen.primary();
            let state = states.get(&socket);
            item.insert(
                "listening".to_owned(),
                json!(primary || state == Some(&AddressState::Listening)),
            );
            if let (false, Some(AddressState::Failed(problem))) = (primary, state) {
                item.insert("problem".to_owned(), json!(problem));
            }
        }
        entries.push(Value::Object(item));
    }

    for name in listen.host_names() {
        let mut item = entry(name, "host name");
        match name.parse::<IpAddr>() {
            Ok(address) => describe_ip(&mut item, address, port),
            Err(_) => {
                item.insert(
                    "url".to_owned(),
                    json!(ListenAddresses::name_url(name, port)),
                );
            }
        }
        entries.push(Value::Object(item));
    }

    json!({
        "addresses": entries,
        "publicAddressesAllowed": listen.refusal().is_lifted(),
        "wildcardConfigured": listen.wildcard_configured(),
    })
}

fn entry(address: &str, kind: &str) -> Map<String, Value> {
    let mut entry = Map::new();
    entry.insert("address".to_owned(), json!(address));
    entry.insert("kind".to_owned(), json!(kind));
    entry
}

/// Adds the class of `address` and, only for a private one, its link.
fn describe_ip(entry: &mut Map<String, Value>, address: IpAddr, port: u16) {
    let class = AddressClass::of(address);
    entry.insert("class".to_owned(), json!(class.as_str()));
    if class.is_private() {
        entry.insert("url".to_owned(), json!(ListenAddresses::url(address, port)));
    }
}
