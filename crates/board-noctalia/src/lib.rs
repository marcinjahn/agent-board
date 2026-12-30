//! The files of the Noctalia plugin that shows the board on the bar.

pub const PLUGIN_ID: &str = "marcinjahn/agent-board";

/// The plugin's directory under Noctalia's `plugins` directory.
pub const DIRECTORY: &str = "agent-board";

/// The `version` of the plugin's manifest.
pub const VERSION: &str = "1.0.0";

pub struct PluginFile {
    /// Relative to the plugin's directory.
    pub path: &'static str,
    pub content: &'static [u8],
}

macro_rules! plugin_files {
    ($($path:literal),+ $(,)?) => {
        &[$(PluginFile {
            path: $path,
            content: include_bytes!(concat!("../../../noctalia/agent-board/", $path)),
        }),+]
    };
}

pub const FILES: &[PluginFile] = plugin_files![
    "README.md",
    "mark-off.svg",
    "mark.luau",
    "mark.svg",
    "plugin.toml",
    "reader.luau",
    "sessions.luau",
    "translations/en.json",
    "view.luau",
];

/// The `id` of a `plugin.toml`; `None` if it has none or does not parse.
#[must_use]
pub fn id_of(manifest: &str) -> Option<String> {
    let manifest: toml::Table = manifest.parse().ok()?;
    Some(manifest.get("id")?.as_str()?.to_owned())
}
