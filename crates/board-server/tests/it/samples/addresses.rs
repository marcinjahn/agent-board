//! The answer about the board's addresses.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use super::{check, until};
use crate::common::{Harness, StandInResponder};
use board_core::listen::ListenAddresses;
use board_core::local_name::LocalName;
use board_server::{AddressState, NameCheckSettings, NameCheckSources};

#[tokio::test]
async fn addresses() {
    let responder = StandInResponder::answering(vec![Ipv4Addr::LOCALHOST.into()]).await;
    let ip = |text: &str| text.parse::<IpAddr>().expect("an address");
    let (listening, failed, waiting) = (ip("203.0.113.5"), ip("2001:db8::5"), ip("203.0.113.6"));
    let board = Harness::with_name_check(
        |config| {
            config.listen = ListenAddresses::new(
                vec![listening, failed, waiting],
                vec!["board.example".to_owned()],
            )
            .allow_public_addresses(true)
            .with_local_name(LocalName::from_host_name("board"));
        },
        NameCheckSettings {
            destination: responder.destination(),
            sources: NameCheckSources::Fixed(vec![Ipv4Addr::LOCALHOST]),
            timeout: Duration::from_secs(10),
            ..NameCheckSettings::default()
        },
    );
    let states = board.app.listen_states();
    states.set(listening, AddressState::Listening);
    states.set(
        failed,
        AddressState::Failed("the address is in use".to_owned()),
    );
    states.set(waiting, AddressState::Waiting);
    let _background = board.app.spawn_background().expect("the name check runs");

    let sample = until(&board, "/api/addresses", |reply| {
        let addresses = reply["addresses"].as_array().expect("a list");
        addresses.iter().any(|one| one["nameCheck"] == "passed")
    })
    .await;

    check("addresses.ts", "AddressesReply", &sample);
}
