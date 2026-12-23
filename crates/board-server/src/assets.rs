//! The page, its terminal queue, size, layout, session-follow, session-starting, item-rules,
//! session-state, mirrored-items, notification-rules, list-update, image-attach and
//! initiative-section scripts, the userscript, the icons, the terminal emulator and the symbols font,
//! which the server serves from the repository root.

use std::borrow::Cow;

use rust_embed::RustEmbed;

use crate::error::Error;

/// Release builds embed the files; debug builds read them from disk on every request.
#[derive(RustEmbed)]
// Relative to the manifest of this crate: the repository root.
#[folder = "../.."]
#[include = "board.html"]
#[include = "deploy-hub.user.js"]
#[include = "terminal-queue.js"]
#[include = "terminal-size.js"]
#[include = "page-layout.js"]
#[include = "session-follow.js"]
#[include = "session-starting.js"]
#[include = "item-rules.js"]
#[include = "session-state.js"]
#[include = "mirrored-items.js"]
#[include = "notification-rules.js"]
#[include = "list-update.js"]
#[include = "image-attach.js"]
#[include = "initiative-section.js"]
#[include = "icons/favicon.svg"]
#[include = "icons/favicon-badge.svg"]
#[include = "icons/favicon.ico"]
#[include = "icons/apple-touch-icon.png"]
#[include = "vendor/xterm/xterm.js"]
#[include = "vendor/xterm/xterm.css"]
#[include = "vendor/nerd-fonts/SymbolsNerdFontMono-Regular.ttf"]
struct Assets;

pub(crate) const PAGE: &str = "board.html";
pub(crate) const USERSCRIPT: &str = "deploy-hub.user.js";
pub(crate) const TERMINAL_QUEUE: &str = "terminal-queue.js";
pub(crate) const TERMINAL_SIZE: &str = "terminal-size.js";
pub(crate) const PAGE_LAYOUT: &str = "page-layout.js";
pub(crate) const SESSION_FOLLOW: &str = "session-follow.js";
pub(crate) const SESSION_STARTING: &str = "session-starting.js";
pub(crate) const ITEM_RULES: &str = "item-rules.js";
pub(crate) const SESSION_STATE: &str = "session-state.js";
pub(crate) const MIRRORED_ITEMS: &str = "mirrored-items.js";
pub(crate) const NOTIFICATION_RULES: &str = "notification-rules.js";
pub(crate) const LIST_UPDATE: &str = "list-update.js";
pub(crate) const IMAGE_ATTACH: &str = "image-attach.js";
pub(crate) const INITIATIVE_SECTION: &str = "initiative-section.js";
pub(crate) const FAVICON: &str = "icons/favicon.svg";
pub(crate) const FAVICON_BADGE: &str = "icons/favicon-badge.svg";
pub(crate) const FAVICON_ICO: &str = "icons/favicon.ico";
pub(crate) const APPLE_TOUCH_ICON: &str = "icons/apple-touch-icon.png";
pub(crate) const TERMINAL_SCRIPT: &str = "vendor/xterm/xterm.js";
pub(crate) const TERMINAL_STYLE: &str = "vendor/xterm/xterm.css";
pub(crate) const SYMBOLS_FONT: &str = "vendor/nerd-fonts/SymbolsNerdFontMono-Regular.ttf";

/// An asset's bytes and the SHA-256 of them.
pub(crate) struct Asset {
    pub(crate) data: Cow<'static, [u8]>,
    pub(crate) sha256: [u8; 32],
}

pub(crate) fn get(name: &'static str) -> Result<Asset, Error> {
    Assets::get(name)
        .map(|file| Asset {
            sha256: file.metadata.sha256_hash(),
            data: file.data,
        })
        .ok_or(Error::MissingAsset(name))
}
