use axum::http::StatusCode;
use qrcode::QrCode;
use qrcode::render::svg;

use crate::error::Error;
use crate::handlers::addresses::phone_links;
use crate::state::AppState;

/// The QR code, as an SVG document, of the link of the phone link reported as `address`. Only the
/// links the board itself reports are encoded, never text the caller supplies.
pub(crate) fn svg(app: &AppState, address: Option<&str>) -> Result<String, Error> {
    let address = address.ok_or_else(|| Error::bad_request("an address is needed"))?;
    let link = phone_links(app)
        .into_iter()
        .find(|link| link.address == address)
        .ok_or_else(|| {
            Error::rejected(StatusCode::NOT_FOUND, format!("no QR code for {address}"))
        })?;
    let code = QrCode::new(link.url.as_bytes()).map_err(|error| {
        Error::rejected(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("the QR code of {address} could not be drawn: {error}"),
        )
    })?;
    Ok(code.render::<svg::Color<'_>>().build())
}
