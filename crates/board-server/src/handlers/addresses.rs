use std::net::{IpAddr, Ipv4Addr};

use board_core::listen::ListenAddresses;
use serde_json::{Map, Value, json};

use crate::addresses::AddressState;
use crate::state::AppState;

/// The addresses the board is reachable at: loopback, every configured listen address with
/// whether it is listening, and every configured host name. It reads nothing the board lock
/// guards.
pub(crate) fn get(app: &AppState) -> Value {
    let (port, listen) = (app.config.port, &app.config.listen);
    let states = app.listen_states.snapshot();

    let mut entries = vec![json!({
        "address": "127.0.0.1",
        "kind": "loopback",
        "url": ListenAddresses::url(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
        "listening": true,
    })];
    for &address in listen.addresses() {
        let socket = listen.served_by(address);
        let primary = socket == listen.primary();
        let state = states.get(&socket);
        let mut entry = Map::new();
        entry.insert("address".to_owned(), json!(address.to_string()));
        entry.insert("kind".to_owned(), json!("listen address"));
        if !address.is_unspecified() {
            entry.insert("url".to_owned(), json!(ListenAddresses::url(address, port)));
        }
        entry.insert(
            "listening".to_owned(),
            json!(primary || state == Some(&AddressState::Listening)),
        );
        if let (false, Some(AddressState::Failed(problem))) = (primary, state) {
            entry.insert("problem".to_owned(), json!(problem));
        }
        entries.push(Value::Object(entry));
    }
    for name in listen.host_names() {
        entries.push(json!({
            "address": name,
            "kind": "host name",
            "url": ListenAddresses::name_url(name, port),
        }));
    }
    json!({ "addresses": entries })
}
