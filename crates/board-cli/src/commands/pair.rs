//! The `pair` command: a pairing code for a new device, made over the owner's channel. It never
//! starts the board server.

use std::io::{IsTerminal, stdout};
use std::process::ExitCode;

use board_core::config::HTTPS_ADDRESS_VARIABLE;
use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;
use qrcode::types::QrError;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::json;

use crate::client::Client;
use crate::commands::Failure;
use crate::commands::running_server::{TIMEOUT, owners_failure, printable, read, span};
use crate::context::Context;

/// The answer of `POST /api/pairing-codes`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairingCode {
    code: String,
    expires_in_seconds: u64,
    link: String,
    /// The server draws one only for a link that a phone can open, one at the https address.
    qr_code: Option<IgnoredAny>,
}

/// Black on white, whatever colours the terminal has, as a scanner wants it.
const BLACK_ON_WHITE: &str = "\x1b[38;5;16;48;5;231m";
const PLAIN: &str = "\x1b[0m";

/// Prints a new pairing code, for a device that will be called `name` when one is given.
///
/// # Errors
///
/// Fails when the server does not run, does not take the command over the owner's channel, or
/// makes no code.
pub fn run(name: Option<&str>) -> Result<ExitCode, Failure> {
    let ctx = Context::from_env().map_err(|error| Failure::new(error.to_string()))?;
    let client = Client::of_owner(&ctx);
    let request = name.map_or_else(|| json!({}), |name| json!({"name": name}));
    let reply = client
        .post_without_starting("pairing-codes", &request.to_string(), TIMEOUT)
        .map_err(|error| owners_failure(&client, &error))?;
    let made: PairingCode = read(&reply)?;
    let link = printable(&made.link);
    let qr_code = drawn(&link, stdout().is_terminal())
        .map_err(|error| Failure::new(format!("the QR code could not be drawn: {error}")));
    println!("pairing code: {}", printable(&made.code));
    println!(
        "it pairs one device, within {}",
        span(made.expires_in_seconds)
    );
    println!("pairing link: {link}");
    println!("{}", qr_code?);
    if made.qr_code.is_none() {
        println!(
            "a phone cannot open this link: set {HTTPS_ADDRESS_VARIABLE} to the board's https address"
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// The QR code of `text` in half blocks, two rows of it to a line.
fn drawn(text: &str, coloured: bool) -> Result<String, QrError> {
    let drawing = QrCode::new(text.as_bytes())?
        .render::<Dense1x2>()
        .build();
    if !coloured {
        return Ok(drawing);
    }
    let lines: Vec<String> = drawing
        .lines()
        .map(|line| format!("{BLACK_ON_WHITE}{line}{PLAIN}"))
        .collect();
    Ok(lines.join("\n"))
}
