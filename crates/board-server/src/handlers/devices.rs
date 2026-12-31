//! Pairing devices, listing and revoking them, and the tickets they open terminals with. A code, a
//! token and a ticket are secrets: each is told once, in the reply that makes it, and no error,
//! event or log holds one.

use std::net::Ipv4Addr;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use board_core::board::Fields;
use board_core::listen::{HttpsAddress, ListenAddresses};
use board_core::time::format_seconds;
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::caller::Credential;
use crate::error::Error;
use crate::handlers::qr;
use crate::paired_devices::{CODE_LIFE, Maker, PairingError, TICKET_LIFE};
use crate::routes::{starting_terminal, terminal_session};
use crate::state::AppState;

#[derive(Deserialize)]
struct NewCode {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Redemption {
    code: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Opening {
    terminal: String,
}

/// Makes a pairing code, for the device that asks or for the owner.
pub(crate) fn make_code(
    app: &AppState,
    input: Fields,
    credential: Credential,
) -> Result<Value, Error> {
    let NewCode { name } = read(input, "name must be a text")?;
    let maker = match credential {
        Credential::DeviceToken(token) => Maker::Device(token),
        Credential::SessionKey(_) | Credential::NotRecognised | Credential::None => Maker::Owner,
    };
    let code = app
        .paired_devices
        .make_code(name.as_deref(), maker)?
        .expose();
    let https_address = app.config.listen.https_address();
    let board = https_address.map_or_else(
        || ListenAddresses::url(Ipv4Addr::LOCALHOST.into(), app.config.port),
        HttpsAddress::url,
    );
    // In the fragment, which a browser does not send.
    let link = format!("{board}#pair={code}");
    let mut answer = json!({
        "code": code,
        "expiresInSeconds": CODE_LIFE.as_secs(),
        "link": link,
    });
    // A phone cannot open a loopback link, so only the https address is worth scanning.
    if https_address.is_some() {
        let qr_code = qr::drawn(&link).map_err(|error| {
            Error::rejected(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("the QR code of the pairing link could not be drawn: {error}"),
            )
        })?;
        answer["qrCode"] = qr_code.into();
    }
    Ok(answer)
}

pub(crate) async fn redeem(app: Arc<AppState>, input: Fields) -> Result<Value, Error> {
    let Redemption { code, name } = read(input, "code must be a pairing code and name a text")?;
    tokio::task::spawn_blocking(move || {
        let device = app.paired_devices.redeem(&code, name.as_deref())?;
        record(&app, "device_paired", &device.name);
        Ok(json!({
            "token": device.token.expose(),
            "name": device.name,
        }))
    })
    .await?
}

pub(crate) fn list(app: &AppState) -> Result<Value, Error> {
    let devices: Vec<Value> = app
        .paired_devices
        .list()?
        .into_iter()
        .map(|device| {
            json!({
                "name": device.name,
                "pairedOn": device.paired_on.to_string(),
                "lastUse": device.last_use.map(format_seconds),
            })
        })
        .collect();
    Ok(json!({"devices": devices}))
}

pub(crate) async fn revoke(app: Arc<AppState>, input: Fields) -> Result<Value, Error> {
    let Named { name } = read(input, "name must be the name of a paired device")?;
    tokio::task::spawn_blocking(move || {
        let revoked = app.paired_devices.revoke(&name)?;
        record(&app, "device_revoked", &revoked);
        Ok(json!({"name": revoked}))
    })
    .await?
}

/// Makes a ticket for the terminal that the request names by its path.
pub(crate) fn make_ticket(
    app: &AppState,
    input: Fields,
    credential: Credential,
) -> Result<Value, Error> {
    let Credential::DeviceToken(token) = credential else {
        return Err(PairingError::NotPaired.into());
    };
    let Opening { terminal } = read(input, "terminal must be the path of a terminal")?;
    if terminal_session(&Method::GET, &terminal).is_none()
        && starting_terminal(&Method::GET, &terminal).is_none()
    {
        return Err(Error::bad_request(
            "terminal must be the path of a terminal, as /api/sessions/<id>/terminal",
        ));
    }
    let ticket = app.paired_devices.make_ticket(&token, terminal)?;
    Ok(json!({
        "ticket": ticket.expose(),
        "expiresInSeconds": TICKET_LIFE.as_secs(),
    }))
}

fn record(app: &AppState, event: &str, device: &str) {
    app.events()
        .record(Timestamp::now(), event, [("device", device.into())]);
}

/// The request in `input`. The parser's own message is not passed on: it can quote what was sent.
fn read<T: DeserializeOwned>(input: Fields, refused: &'static str) -> Result<T, Error> {
    T::deserialize(Value::Object(input)).map_err(|_| Error::bad_request(refused))
}
