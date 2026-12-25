//! The page, its stylesheets, its own script, its terminal queue, size, storage-carry-over, layout,
//! session-follow, session-starting, item-rules, session-state, mirrored-items,
//! notification-rules, push-rules, list-update, image-attach, views and initiative-section scripts,
//! the view modules, the service worker, the web app manifest, the userscript, the icons, the
//! terminal emulator and the symbols font, which the server serves from the repository root.

use std::borrow::Cow;

use rust_embed::RustEmbed;

use crate::error::Error;

/// Release builds embed the files; debug builds read them from disk on every request.
#[derive(RustEmbed)]
// Relative to the manifest of this crate: the repository root.
#[folder = "../.."]
#[include = "board.html"]
#[include = "board.js"]
#[include = "styles/tokens.css"]
#[include = "styles/base.css"]
#[include = "styles/layout.css"]
#[include = "styles/components.css"]
#[include = "deploy-hub.user.js"]
#[include = "terminal-queue.js"]
#[include = "terminal-size.js"]
#[include = "storage-carry-over.js"]
#[include = "page-layout.js"]
#[include = "session-follow.js"]
#[include = "session-starting.js"]
#[include = "item-rules.js"]
#[include = "session-state.js"]
#[include = "mirrored-items.js"]
#[include = "notification-rules.js"]
#[include = "push-rules.js"]
#[include = "list-update.js"]
#[include = "image-attach.js"]
#[include = "views.js"]
#[include = "initiative-section.js"]
#[include = "service-worker.js"]
#[include = "manifest.webmanifest"]
#[include = "icons/favicon.svg"]
#[include = "icons/favicon-badge.svg"]
#[include = "icons/favicon.ico"]
#[include = "icons/apple-touch-icon.png"]
#[include = "vendor/xterm/xterm.js"]
#[include = "vendor/xterm/xterm.css"]
#[include = "vendor/nerd-fonts/SymbolsNerdFontMono-Regular.ttf"]
struct Assets;

/// Declares the embedded set of a directory of view modules: the `.js` files that lie directly in
/// it. A directory without any need not exist.
macro_rules! view_modules {
    ($name:ident, $folder:tt) => {
        #[derive(RustEmbed)]
        #[folder = $folder]
        #[include = "*.js"]
        #[exclude = "*/*"]
        #[allow_missing = true]
        struct $name;
    };
}

view_modules!(ViewModules, "../../views");

pub(crate) const PAGE: &str = "board.html";
pub(crate) const PAGE_SCRIPT: &str = "board.js";
pub(crate) const TOKENS_STYLE: &str = "styles/tokens.css";
pub(crate) const BASE_STYLE: &str = "styles/base.css";
pub(crate) const LAYOUT_STYLE: &str = "styles/layout.css";
pub(crate) const COMPONENTS_STYLE: &str = "styles/components.css";
pub(crate) const USERSCRIPT: &str = "deploy-hub.user.js";
pub(crate) const TERMINAL_QUEUE: &str = "terminal-queue.js";
pub(crate) const TERMINAL_SIZE: &str = "terminal-size.js";
pub(crate) const STORAGE_CARRY_OVER: &str = "storage-carry-over.js";
pub(crate) const PAGE_LAYOUT: &str = "page-layout.js";
pub(crate) const SESSION_FOLLOW: &str = "session-follow.js";
pub(crate) const SESSION_STARTING: &str = "session-starting.js";
pub(crate) const ITEM_RULES: &str = "item-rules.js";
pub(crate) const SESSION_STATE: &str = "session-state.js";
pub(crate) const MIRRORED_ITEMS: &str = "mirrored-items.js";
pub(crate) const NOTIFICATION_RULES: &str = "notification-rules.js";
pub(crate) const PUSH_RULES: &str = "push-rules.js";
pub(crate) const LIST_UPDATE: &str = "list-update.js";
pub(crate) const IMAGE_ATTACH: &str = "image-attach.js";
pub(crate) const VIEWS: &str = "views.js";
pub(crate) const INITIATIVE_SECTION: &str = "initiative-section.js";
pub(crate) const SERVICE_WORKER: &str = "service-worker.js";
pub(crate) const MANIFEST: &str = "manifest.webmanifest";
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

/// The view module of the file name `name`, if there is one.
pub(crate) fn view_module(name: &str) -> Option<Cow<'static, [u8]>> {
    module_in::<ViewModules>(name)
}

fn module_in<Modules: RustEmbed>(name: &str) -> Option<Cow<'static, [u8]>> {
    // Only a name of the set is looked up: reading from disk, `get` would also follow a path that
    // leads through the directory.
    Modules::iter()
        .any(|held| held == name)
        .then(|| Modules::get(name))
        .flatten()
        .map(|file| file.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    view_modules!(MadeUpModules, "tests/fixtures/view-modules");
    view_modules!(NoModules, "tests/fixtures/no-view-modules");

    #[test]
    fn a_view_module_is_found_by_its_file_name() {
        let module = module_in::<MadeUpModules>("sample.js");

        assert!(module.is_some_and(|data| data.starts_with(b"/* A made-up view module")));
    }

    #[test]
    fn nothing_but_the_name_of_a_module_is_found() {
        for name in [
            "",
            "unknown.js",
            "sample",
            "Sample.js",
            "notes.txt",
            "nested/inner.js",
            "inner.js",
            "./sample.js",
            "/sample.js",
            "nested/../sample.js",
            "..",
            "../view-modules/sample.js",
            "%2e%2e/view-modules/sample.js",
            "nested%2Finner.js",
            "..\\view-modules\\sample.js",
        ] {
            assert!(module_in::<MadeUpModules>(name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_directory_that_is_not_there_holds_no_module() {
        assert!(module_in::<NoModules>("sample.js").is_none());
    }
}
