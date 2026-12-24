//! What the state directory's own files and subdirectories are called.

use std::time::Duration;

/// Holds the board of each session, `<sid>.json`.
pub const BOARDS: &str = "boards";
/// Holds the registration record of each session, `<sid>.json`.
pub const SESSIONS: &str = "sessions";
/// Holds the lifeline file of each session, `<sid>`.
pub const LIFELINES: &str = "lifelines";
/// Holds the images the board took, in a directory for each session host, `<session host>/`.
pub const IMAGES: &str = "images";
/// Held a directory for each running watcher, `<watcher>/`, while sessions had one.
pub const WATCHERS: &str = "watchers";
/// Held the width each terminal window had before its board opened, `<window>.json`, while a
/// desktop shortcut opened boards beside them.
pub const LAYOUTS: &str = "layouts";

/// The directories sessions were recently started in.
pub const RECENT_DIRECTORIES: &str = "recent-directories.json";

/// The extension of the file a write goes to before it replaces the file it is meant for.
pub const UNFINISHED_EXTENSION: &str = "tmp";

/// A running watcher marked its directory far more often than this, so one left unmarked for longer
/// belongs to a watcher that has ended.
pub const WATCHER_STALE_AFTER: Duration = Duration::from_hours(1);
