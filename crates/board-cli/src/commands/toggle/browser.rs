//! The board's own browser instance, and opening the board in it.
//!
//! Board windows run as a Zen instance of their own under a Wayland app id, apart from the
//! user's Zen, with a profile of its own.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_desktop::umbriel::{Umbriel, UmbrielError, jq_text};
use serde_json::Value;

use super::notify;
use crate::context::Context;

const ZEN_FLATPAK: &str = "app.zen_browser.zen";
const DEFAULT_APP_ID: &str = "session-board";
const PROFILE_NAME: &str = "board";
const KEEPALIVE_TITLE: &str = "Session board keep-alive";
const KEEPALIVE_PAGE: &str = "keepalive.html";
const KEEPALIVE_APPEAR: Duration = Duration::from_secs(15);
const KEEPALIVE_POLL: Duration = Duration::from_millis(100);

/// With http(s) not "exposed", Zen hands every clicked link to the system URL handler instead of
/// loading it, so links land in the user's own Zen and the board window never navigates away.
const PROFILE_PREFS: &str = r#"user_pref("network.protocol-handler.expose.https", false);
user_pref("network.protocol-handler.expose.http", false);
user_pref("network.protocol-handler.warn-external.https", false);
user_pref("network.protocol-handler.warn-external.http", false);
user_pref("security.external_protocol_requires_permission", false);
user_pref("dom.block_external_protocol_navigation_from_sandbox", false);
user_pref("zen.welcome-screen.seen", true);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.sessionstore.resume_from_crash", false);
user_pref("zen.window-sync.enabled", false);
"#;

/// Zen restores its previous tabs on every start, whatever the startup prefs say, so each open
/// would add one more board tab to the pile. Starting without a saved session keeps it at one.
const SAVED_SESSIONS: [&str; 4] = [
    "zen-sessions.jsonlz4",
    "zen-sessions-backup",
    "sessionstore.jsonlz4",
    "sessionstore-backups",
];

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The user has been told through a notification.
    #[error("no Zen browser found")]
    NoBrowser,
    #[error("the home directory is unknown, so the browser profile cannot be placed")]
    UnknownHome,
    #[error("cannot create {}: {source}", .path.display())]
    CreateProfile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot start the browser: {0}")]
    Launch(#[source] io::Error),
}

/// The command that starts the browser. It may carry arguments, such as `flatpak run <app>`, and
/// is split on whitespace the way an unquoted shell expansion splits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browser {
    command: OsString,
}

impl Browser {
    fn new(command: impl Into<OsString>) -> Self {
        Self {
            command: command.into(),
        }
    }

    fn words(&self) -> impl Iterator<Item = &OsStr> {
        self.command
            .as_bytes()
            .split(|byte| matches!(byte, b' ' | b'\t' | b'\n'))
            .filter(|word| !word.is_empty())
            .map(OsStr::from_bytes)
    }

    fn is_flatpak(&self) -> bool {
        self.command.as_bytes().starts_with(b"flatpak ")
    }
}

/// The Wayland app id the board windows run under.
pub(super) fn app_id() -> OsString {
    env_text("SESSION_BOARD_APP_ID").unwrap_or_else(|| DEFAULT_APP_ID.into())
}

/// The browser to open boards in: the one the user named, else Zen as found on `PATH`, else the
/// Zen flatpak.
#[must_use]
pub fn browser() -> Option<Browser> {
    find_browser(env_text, flatpak_installed)
}

fn find_browser(
    var: impl Fn(&str) -> Option<OsString>,
    flatpak_installed: impl FnOnce() -> bool,
) -> Option<Browser> {
    if let Some(command) = var("SESSION_BOARD_BROWSER") {
        return Some(Browser::new(command));
    }
    let on_path = var("PATH").and_then(|path| {
        ["zen", "zen-browser"]
            .into_iter()
            .find(|name| std::env::split_paths(&path).any(|dir| is_executable(&dir.join(name))))
    });
    if let Some(name) = on_path {
        return Some(Browser::new(name));
    }
    flatpak_installed().then(|| Browser::new(format!("flatpak run {ZEN_FLATPAK}")))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

fn flatpak_installed() -> bool {
    Command::new("flatpak")
        .args(["info", ZEN_FLATPAK])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Where the profiles of the board's browser live, or `None` when that depends on a home
/// directory that is unknown. The Zen flatpak only sees its own data directory, so its profiles
/// have to live there.
#[must_use]
pub fn profile_root(browser: &Browser) -> Option<PathBuf> {
    profile_root_in(browser, env_text)
}

fn profile_root_in(browser: &Browser, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(profiles) = var("SESSION_BOARD_PROFILES") {
        return Some(profiles.into());
    }
    let home = || var("HOME").map(PathBuf::from);
    let root = if browser.is_flatpak() {
        home()?
            .join(".var/app")
            .join(ZEN_FLATPAK)
            .join("data/session-board/profiles")
    } else {
        var("XDG_DATA_HOME")
            .map_or_else(
                || home().map(|home| home.join(".local/share")),
                |data| Some(data.into()),
            )?
            .join("session-board/profiles")
    };
    Some(root)
}

/// An environment variable, where an empty one counts as unset.
fn env_text(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

fn write_profile_prefs(profile: &Path) -> io::Result<()> {
    fs::write(profile.join("user.js"), PROFILE_PREFS)
}

fn forget_tabs(profile: &Path) -> io::Result<()> {
    for name in SAVED_SESSIONS {
        let path = profile.join(name);
        let removed = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(error) => Err(error),
        };
        match removed {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// The browser instance that shows the boards, kept apart from the user's own by its profile and
/// its app id.
struct Instance<'a> {
    browser: &'a Browser,
    app_id: &'a OsStr,
    profile: &'a Path,
}

impl Instance<'_> {
    /// Starts the browser, or opens a window in the instance that runs, detached from this
    /// process.
    fn launch(&self, url: &OsStr) -> io::Result<()> {
        let status = Command::new("setsid")
            .arg("-f")
            .args(self.browser.words())
            .arg("--profile")
            .arg(self.profile)
            .arg("--name")
            .arg(self.app_id)
            .arg("--new-window")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("setsid failed: {status}")))
        }
    }

    fn is_running(&self) -> bool {
        let mut pattern = OsString::from("--profile ");
        pattern.push(self.profile);
        pattern.push(" ");
        Command::new("pgrep")
            .args(["-f", "--"])
            .arg(pattern)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// Starts the instance, with a blank window that keeps it running, and returns once that
    /// window is up, which is when the instance takes further windows and when that window can be
    /// told apart from a board. Starting Zen takes far longer than opening a window in a running
    /// one.
    ///
    /// Whether the window appeared is returned, not whether everything went as planned: a browser
    /// that was started badly shows no window, which is what ends the wait.
    fn start(&self, umbriel: &Umbriel) -> bool {
        let page = self.profile.join(KEEPALIVE_PAGE);
        let prepared = write_profile_prefs(self.profile)
            .and_then(|()| forget_tabs(self.profile))
            .and_then(|()| {
                fs::write(
                    &page,
                    format!(
                        "<!doctype html><meta charset=\"utf-8\"><title>{KEEPALIVE_TITLE}</title>\n"
                    ),
                )
            });
        if let Err(error) = prepared {
            tracing::debug!(%error, "cannot prepare the browser profile");
        }
        let mut url = OsString::from("file://");
        url.push(&page);
        if let Err(error) = self.launch(&url) {
            tracing::debug!(%error, "cannot start the browser");
        }
        self.wait_for_keepalive(umbriel, KEEPALIVE_APPEAR)
    }

    fn wait_for_keepalive(&self, umbriel: &Umbriel, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            // A window manager that does not answer is the same as a window that is not there yet.
            if keepalive_window_ids(umbriel, self.app_id).is_ok_and(|ids| !ids.is_empty()) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            sleep(KEEPALIVE_POLL);
        }
    }
}

/// The ids of the keep-alive windows of the board's browser.
///
/// # Errors
///
/// Returns [`UmbrielError`] when umbriel cannot list the windows.
fn keepalive_window_ids(umbriel: &Umbriel, app_id: &OsStr) -> Result<Vec<String>, UmbrielError> {
    let windows = umbriel.windows()?;
    let windows: Vec<&Value> = match &windows {
        Value::Array(items) => items.iter().collect(),
        Value::Object(object) => object.values().collect(),
        _ => Vec::new(),
    };
    Ok(windows
        .into_iter()
        .filter(|window| is_browser_window(window, app_id) && is_keepalive(window))
        .map(window_id)
        .collect())
}

/// The ids of the windows that show a board, among `windows`.
pub(super) fn board_window_ids(windows: &[Value], app_id: &OsStr) -> Vec<String> {
    windows
        .iter()
        .filter(|window| is_browser_window(window, app_id) && !is_keepalive(window))
        .map(window_id)
        .collect()
}

fn window_id(window: &Value) -> String {
    jq_text(window.get("id").unwrap_or(&Value::Null))
}

fn is_browser_window(window: &Value, app_id: &OsStr) -> bool {
    window
        .get("app_id")
        .and_then(Value::as_str)
        .is_some_and(|window_app_id| OsStr::new(window_app_id) == app_id)
}

fn is_keepalive(window: &Value) -> bool {
    window
        .get("title")
        .and_then(Value::as_str)
        .is_some_and(|title| title.starts_with(KEEPALIVE_TITLE))
}

/// Opens the board of session `sid` in a window of the board's browser, starting the browser
/// first when it does not run.
///
/// # Errors
///
/// Returns [`OpenError`] when there is no browser, its profile cannot be created, or it cannot be
/// started.
pub fn open_board(ctx: &Context, umbriel: &Umbriel, sid: &str) -> Result<(), OpenError> {
    let Some(browser) = browser() else {
        notify("Zen browser not found. Set SESSION_BOARD_BROWSER.");
        return Err(OpenError::NoBrowser);
    };
    let profile = profile_root(&browser)
        .ok_or(OpenError::UnknownHome)?
        .join(PROFILE_NAME);
    fs::create_dir_all(&profile).map_err(|source| OpenError::CreateProfile {
        path: profile.clone(),
        source,
    })?;
    let app_id = app_id();
    let instance = Instance {
        browser: &browser,
        app_id: &app_id,
        profile: &profile,
    };
    if !instance.is_running() && !instance.start(umbriel) {
        notify("The board's keep-alive window did not appear; the board may open slowly.");
    }
    let url = format!("http://127.0.0.1:{}/#{sid}", ctx.endpoint.port);
    instance.launch(OsStr::new(&url)).map_err(OpenError::Launch)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use board_desktop::umbriel::test_support::StubUmbriel;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    fn lookup<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, value)| *key == name && !value.is_empty())
                .map(|(_, value)| OsString::from(*value))
        }
    }

    fn command(browser: Option<Browser>) -> Option<OsString> {
        browser.map(|browser| browser.command)
    }

    fn executable(dir: &Path, name: &str) {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").expect("script is written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("script is executable");
    }

    #[test]
    fn the_browser_the_user_named_wins() {
        let found = find_browser(
            lookup(&[
                ("SESSION_BOARD_BROWSER", "my-zen --private"),
                ("PATH", "/bin"),
            ]),
            || true,
        );

        assert_eq!(command(found), Some("my-zen --private".into()));
    }

    #[test]
    fn zen_is_looked_up_on_the_path_in_order() {
        let first = TempDir::new().expect("temp dir");
        let second = TempDir::new().expect("temp dir");
        executable(second.path(), "zen-browser");
        let path = format!("{}:{}", first.path().display(), second.path().display());
        let vars = [("SESSION_BOARD_BROWSER", ""), ("PATH", path.as_str())];

        assert_eq!(
            command(find_browser(lookup(&vars), || true)),
            Some("zen-browser".into())
        );

        executable(first.path(), "zen");
        assert_eq!(
            command(find_browser(lookup(&vars), || true)),
            Some("zen".into())
        );
    }

    #[test]
    fn a_file_on_the_path_that_cannot_run_is_not_a_browser() {
        let dir = TempDir::new().expect("temp dir");
        fs::write(dir.path().join("zen"), "").expect("file is written");
        let path = dir.path().display().to_string();

        let found = find_browser(lookup(&[("PATH", path.as_str())]), || false);

        assert_eq!(found, None);
    }

    #[test]
    fn the_flatpak_is_the_last_resort() {
        let found = find_browser(lookup(&[("PATH", "/nonexistent")]), || true);

        assert_eq!(
            command(found),
            Some("flatpak run app.zen_browser.zen".into())
        );
        assert_eq!(find_browser(lookup(&[]), || false), None);
    }

    #[test]
    fn a_command_is_split_on_whitespace() {
        let browser = Browser::new(" flatpak  run\tapp.zen_browser.zen\n");

        let words: Vec<_> = browser.words().collect();

        assert_eq!(words, ["flatpak", "run", "app.zen_browser.zen"]);
    }

    #[test]
    fn profiles_are_placed_by_the_user_then_the_flatpak_then_the_data_home() {
        let plain = Browser::new("zen");
        let flatpak = Browser::new("flatpak run app.zen_browser.zen");
        let home = [("HOME", "/home/u")];

        let root =
            |browser: &Browser, vars: &[(&str, &str)]| profile_root_in(browser, lookup(vars));

        assert_eq!(
            root(
                &flatpak,
                &[("SESSION_BOARD_PROFILES", "/p"), ("HOME", "/home/u")]
            ),
            Some("/p".into())
        );
        assert_eq!(
            root(&flatpak, &home),
            Some("/home/u/.var/app/app.zen_browser.zen/data/session-board/profiles".into())
        );
        assert_eq!(
            root(&plain, &[("HOME", "/home/u"), ("XDG_DATA_HOME", "/data")]),
            Some("/data/session-board/profiles".into())
        );
        assert_eq!(
            root(&plain, &home),
            Some("/home/u/.local/share/session-board/profiles".into())
        );
        assert_eq!(
            root(&plain, &[("XDG_DATA_HOME", "/data")]),
            Some("/data/session-board/profiles".into())
        );
        assert_eq!(root(&plain, &[]), None);
        assert_eq!(root(&flatpak, &[]), None);
    }

    #[test]
    fn a_command_is_a_flatpak_only_when_its_first_word_is() {
        assert!(Browser::new("flatpak run x").is_flatpak());
        assert!(!Browser::new("flatpak").is_flatpak());
        assert!(!Browser::new("/usr/bin/flatpak run x").is_flatpak());
    }

    #[test]
    fn the_preferences_are_the_eleven_lines_written_to_user_js() {
        let dir = TempDir::new().expect("temp dir");

        write_profile_prefs(dir.path()).expect("prefs are written");

        let prefs = fs::read_to_string(dir.path().join("user.js")).expect("user.js exists");
        assert_eq!(prefs.lines().count(), 11);
        assert!(prefs.ends_with(");\n"));
        assert!(
            prefs.starts_with("user_pref(\"network.protocol-handler.expose.https\", false);\n")
        );
        assert!(prefs.ends_with("user_pref(\"zen.window-sync.enabled\", false);\n"));
    }

    #[test]
    fn saved_sessions_are_removed_and_the_rest_of_the_profile_is_kept() {
        let dir = TempDir::new().expect("temp dir");
        let profile = dir.path();
        fs::write(profile.join("zen-sessions.jsonlz4"), "").expect("file");
        fs::write(profile.join("sessionstore.jsonlz4"), "").expect("file");
        fs::create_dir_all(profile.join("sessionstore-backups")).expect("dir");
        fs::write(profile.join("sessionstore-backups/recovery.jsonlz4"), "").expect("file");
        fs::write(profile.join("prefs.js"), "").expect("file");

        forget_tabs(profile).expect("sessions are forgotten");
        forget_tabs(profile).expect("nothing left is no error");

        let mut left: Vec<_> = fs::read_dir(profile)
            .expect("profile is listed")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["prefs.js"]);
    }

    #[test]
    fn keepalive_windows_are_told_from_boards_by_app_id_and_title() {
        let windows = json!([
            {"id": "keep", "app_id": "session-board", "title": "Session board keep-alive - Zen"},
            {"id": "board", "app_id": "session-board", "title": "Board - Zen"},
            {"id": "untitled", "app_id": "session-board"},
            {"id": "other", "app_id": "zen", "title": "Session board keep-alive"},
        ]);
        let stub = StubUmbriel::new().reply("windows", &windows.to_string());

        assert_eq!(
            keepalive_window_ids(&stub.client(), OsStr::new("session-board"))
                .expect("windows are listed"),
            ["keep"]
        );
        let windows = windows.as_array().expect("an array");
        assert_eq!(
            board_window_ids(windows, OsStr::new("session-board")),
            ["board", "untitled"]
        );
    }

    #[test]
    fn the_wait_for_the_keepalive_window_ends_with_the_window_or_the_timeout() {
        let without = StubUmbriel::new().reply("windows", "[]");
        let with = StubUmbriel::new().reply(
            "windows",
            r#"[{"id": "k", "app_id": "session-board", "title": "Session board keep-alive"}]"#,
        );
        let failing = StubUmbriel::new().failing("windows");
        let browser = Browser::new("/nonexistent/browser");
        let profile = TempDir::new().expect("temp dir");
        let instance = Instance {
            browser: &browser,
            app_id: OsStr::new("session-board"),
            profile: profile.path(),
        };

        assert!(instance.wait_for_keepalive(&with.client(), Duration::ZERO));
        assert!(!instance.wait_for_keepalive(&without.client(), Duration::from_millis(250)));
        assert!(!instance.wait_for_keepalive(&failing.client(), Duration::from_millis(250)));
        assert!(without.calls().len() >= 2, "the window is looked for again");
    }

    #[test]
    fn an_instance_runs_while_a_process_has_its_profile_on_its_command_line() {
        let browser = Browser::new("/nonexistent/browser");
        let dir = TempDir::new().expect("temp dir");
        let profile = dir.path().join("board");
        let instance = Instance {
            browser: &browser,
            app_id: OsStr::new("session-board"),
            profile: &profile,
        };
        assert!(!instance.is_running());

        let mut running = Command::new("sh")
            .args(["-c", "read _", "browser", "--profile"])
            .arg(&profile)
            .arg("--name")
            .stdin(Stdio::piped())
            .spawn()
            .expect("a process is started");
        let found = instance.is_running();
        drop(running.stdin.take());
        running.wait().expect("the process is reaped");

        assert!(found);
    }
}
