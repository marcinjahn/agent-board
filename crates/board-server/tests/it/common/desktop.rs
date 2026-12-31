//! A desktop of stand-ins on which the board starts sessions: the user manager, `systemd-run`, a
//! terminal and the directory the session hosts listen in.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use board_core::config::Config;
use board_desktop::placement::Timings;
use board_desktop::terminal::shell_quote;
use board_server::StartTimings;
use board_session_host::socket_dir::{SessionName, SessionNaming, SocketDirectory};
use tempfile::TempDir;

pub const LAUNCHER: &str = "/checkout/bin/agent-board";

pub fn timings(appear: Duration) -> StartTimings {
    StartTimings {
        placement: Timings {
            appear,
            poll: Duration::from_millis(10),
            ..Timings::default()
        },
        settle: Duration::from_millis(100),
        ..StartTimings::default()
    }
}

pub struct Desktop {
    pub runtime: TempDir,
    server_bin: TempDir,
    session_bin: TempDir,
    pub work: TempDir,
}

impl Desktop {
    pub fn new() -> Self {
        let desktop = Self {
            runtime: tempfile::tempdir().expect("a runtime directory"),
            server_bin: tempfile::tempdir().expect("a directory for the server's programs"),
            session_bin: tempfile::tempdir().expect("a directory for the desktop's programs"),
            work: tempfile::Builder::new()
                .prefix("app")
                .tempdir()
                .expect("a directory to start in"),
        };
        let environment = [
            format!("PATH={}", desktop.session_bin.path().display()),
            "WAYLAND_DISPLAY=wayland-0".to_owned(),
        ]
        .map(|line| shell_quote(&line))
        .join(" ");
        desktop.systemctl(&format!("printf '%s\\n' {environment}"));
        desktop.systemd_run("exit 0");
        executable(desktop.server_bin.path(), "claude-cage", "exit 99");
        executable(desktop.session_bin.path(), "alacritty", "exit 99");
        desktop
    }

    /// Has a server find this desktop.
    pub fn configuration(&self) -> impl FnOnce(&mut Config) + use<> {
        let sockets = self.sockets().path().to_owned();
        let search_path = self.server_bin.path().as_os_str().to_owned();
        move |config| {
            config.control_sockets = Some(sockets);
            config.search_path = Some(search_path);
        }
    }

    pub fn sockets(&self) -> SocketDirectory {
        SocketDirectory::new(self.runtime.path().join("agent-board"))
    }

    /// The directory to start sessions in.
    pub fn directory(&self) -> PathBuf {
        fs::canonicalize(self.work.path()).expect("a canonical directory")
    }

    /// The name of the first session started in [`Desktop::directory`].
    pub fn name(&self) -> SessionName {
        SessionNaming::from_directory(&self.directory())
            .candidates()
            .next()
            .expect("a name")
    }

    /// A machine without agent-cage: the server's `PATH` has no `claude-cage`.
    pub fn remove_claude_cage(&self) {
        fs::remove_file(self.server_bin.path().join("claude-cage")).expect("claude-cage");
    }

    /// A `systemctl` that runs `body` in place of telling the desktop's environment.
    pub fn systemctl(&self, body: &str) {
        executable(self.server_bin.path(), "systemctl", body);
    }

    /// A `systemd-run` that runs `body` in place of the terminal command.
    pub fn systemd_run(&self, body: &str) {
        executable(self.server_bin.path(), "systemd-run", body);
    }

    /// A `systemd-run` that writes down each terminal command and starts nothing.
    pub fn record_commands(&self) {
        let commands = shell_quote(&self.commands_file().to_string_lossy());
        self.systemd_run(&format!(
            "for command; do :; done\nprintf '%s\\n' \"$command\" >> {commands}"
        ));
    }

    pub fn commands_file(&self) -> PathBuf {
        self.runtime.path().join("commands")
    }

    /// Has every stand-in program, with one for umbriel, write down its calls before it does what
    /// it did.
    pub fn record_calls(&self) {
        executable(self.session_bin.path(), "umbriel", "exit 99");
        let calls = shell_quote(&self.calls_file().to_string_lossy());
        for (directory, name) in [
            (&self.server_bin, "systemctl"),
            (&self.server_bin, "systemd-run"),
            (&self.session_bin, "alacritty"),
            (&self.session_bin, "umbriel"),
        ] {
            let script = fs::read_to_string(directory.path().join(name)).expect("a script");
            let body = script.trim_start_matches("#!/bin/sh\n");
            executable(
                directory.path(),
                name,
                &format!("{{ printf '{name}'; printf '\\t%s' \"$@\"; echo; }} >> {calls}\n{body}"),
            );
        }
    }

    fn calls_file(&self) -> PathBuf {
        self.runtime.path().join("calls")
    }

    /// The program and the arguments of each call since [`Self::record_calls`].
    pub fn calls(&self) -> Vec<Vec<String>> {
        fs::read_to_string(self.calls_file())
            .unwrap_or_default()
            .lines()
            .map(|call| call.split('\t').map(str::to_owned).collect())
            .collect()
    }
}

/// The terminal commands that [`Desktop::record_commands`] had written to `file`.
pub fn terminal_commands(file: &Path) -> Vec<String> {
    let text = fs::read_to_string(file).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

/// The value of the launcher's `option` in a terminal command.
pub fn launcher_option(command: &str, option: &str) -> Option<String> {
    let mut words = command.split(' ').map(|word| word.trim_matches('\''));
    words.find(|word| *word == option)?;
    words.next().map(str::to_owned)
}

fn executable(directory: &Path, name: &str, body: &str) {
    let path = directory.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("a script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("an executable");
}
