//! The page, the userscript and the icons, which the server serves from the repository root.

use std::borrow::Cow;

use rust_embed::RustEmbed;

use crate::error::Error;

/// Release builds embed the files; debug builds read them from disk on every request.
#[derive(RustEmbed)]
// Relative to the manifest of this crate: the repository root.
#[folder = "../.."]
#[include = "board.html"]
#[include = "deploy-hub.user.js"]
#[include = "icons/favicon.svg"]
#[include = "icons/favicon-badge.svg"]
#[include = "icons/favicon.ico"]
#[include = "icons/apple-touch-icon.png"]
struct Assets;

pub(crate) const PAGE: &str = "board.html";
pub(crate) const USERSCRIPT: &str = "deploy-hub.user.js";
pub(crate) const FAVICON: &str = "icons/favicon.svg";
pub(crate) const FAVICON_BADGE: &str = "icons/favicon-badge.svg";
pub(crate) const FAVICON_ICO: &str = "icons/favicon.ico";
pub(crate) const APPLE_TOUCH_ICON: &str = "icons/apple-touch-icon.png";

pub(crate) fn read(name: &'static str) -> Result<Cow<'static, [u8]>, Error> {
    Assets::get(name)
        .map(|file| file.data)
        .ok_or(Error::MissingAsset(name))
}
