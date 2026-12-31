//! The board service's systemd user unit and its environment file.

use std::path::Path;

use board_core::forwarding;

use super::{Action, InstallContext, InstallError, text_file};

const DEFAULT_ENV_FILE: &str = "\
# Settings of the board server that runs as the systemd user service agent-board.service.
# `agent-board install` created this file and never changes it. After editing it, run:
#   systemctl --user restart agent-board.service
#
# AGENT_BOARD_PORT and AGENT_BOARD_STATE are not set here: sessions find the server on the
# default port (7433) and state directory (~/.claude/agent-board).
#
# GitHub owners whose pull requests a deploy request is accepted for, comma-separated.
#AGENT_BOARD_DEPLOY_OWNERS=example-org
# Extra addresses to listen on besides 127.0.0.1, separated by commas or spaces; 0.0.0.0 listens
# on every IPv4 interface. No authentication: see the README.
# A tailnet address (Tailscale's 100.x.y.z, from `tailscale ip -4`) can be listed here. That makes
# the board reachable, with no authentication, by every device in the tailnet. Other services use
# the 100.64.0.0/10 range too; the board serves any address in it that is listed or that a
# wildcard covers.
# Public addresses are refused, even under 0.0.0.0 or ::. Private addresses are not: on a cafe,
# hotel or office network a wildcard exposes the board to everyone there, so list addresses.
#AGENT_BOARD_LISTEN_ADDRESSES=
# Extra host names the board may be opened under, for example one your router provides or the
# full MagicDNS name of this machine. <host name>.local and the bare host name are accepted
# without being listed.
#AGENT_BOARD_HOST_NAMES=
# WARNING: setting this to 1 lifts the refusal of public addresses and may put the board, with no
# authentication, on the internet. Leave it unset unless you mean to do that.
#AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES=
# Starting sessions from the page (\"new session\").
# Whether a started session opens in a terminal window on this desktop; it does by default. 0 starts
# it without a window; it is then used from the page or with `agent-board attach`.
#AGENT_BOARD_START_WINDOW=1
# The terminal command: a command line to which the launcher's words are appended, each quoted for
# the shell. The default runs Alacritty.
#AGENT_BOARD_TERMINAL=alacritty -e
# How a started session's window is placed: umbriel (on a new last workspace) or plain (wherever
# the desktop puts it). Unset: umbriel when the desktop's environment names umbriel's socket.
#AGENT_BOARD_WINDOW_MANAGER=
# The monitor a started session's window opens on: its connector name, such as DP-3, or its
# identity (config_name in `umbriel outputs --json`), matched without regard to case. Unset: the
# monitor that has focus; set but not connected: the monitor that has focus, and the start warns.
#AGENT_BOARD_SESSION_OUTPUT=
# The cage's work roots, separated by commas or spaces; a cage started outside them gets --mount-cwd.
#AGENT_BOARD_CAGE_WORK_ROOTS=~/code ~/code-private ~/triage-issues ~/tmp
# The directory the board starts a deploy hub in when a deployment needs one and none runs. Unset:
# the board starts no hub.
#AGENT_BOARD_DEPLOY_HUB_DIRECTORY=
# Where the deploy hub runs: cage or host.
#AGENT_BOARD_DEPLOY_HUB_LOCATION=cage
# The mode of its cage: auto, default, accept-edits, plan, dont-ask or bypass.
#AGENT_BOARD_DEPLOY_HUB_MODE=auto
# The model of a deploy hub the board starts, as `claude --model` takes it. Unset: the model claude
# picks itself.
#AGENT_BOARD_DEPLOY_HUB_MODEL=
# The first prompt it is given.
#AGENT_BOARD_DEPLOY_HUB_PROMPT=/deploy-hub
# Whether it opens in a terminal window on this desktop, whatever AGENT_BOARD_START_WINDOW says: on
# or off.
#AGENT_BOARD_DEPLOY_HUB_WINDOW=off
# Whether the deployments of the deploy queue are followed on GitHub, read with this machine's `gh`;
# they are by default. 0 reads nothing.
#AGENT_BOARD_DEPLOY_FOLLOW=1
# Push notifications to subscribed devices while nobody uses this computer. 1 turns them on: the
# board then sends encrypted messages to Apple's and Google's push services (see the README).
#AGENT_BOARD_PUSH_NOTIFICATIONS=1
# How many seconds without input count as away.
#AGENT_BOARD_AWAY_AFTER_SECONDS=120
# Reading the usage of your Claude subscriptions, as `cswap list --json` reports it. 1 turns it on;
# it is off by default.
#AGENT_BOARD_USAGE=1
# The program that reports it. An absolute path is recommended; a name is looked up on PATH.
#AGENT_BOARD_USAGE_COMMAND=cswap
# Minutes between two readings. At least 4 are used: cswap answers from its own cache for 3 minutes.
#AGENT_BOARD_USAGE_REFRESH_MINUTES=5
# From how many percent of its 5 hours or its week a subscription is shown in orange, 1 to 100; from
# 100 percent used it is red.
#AGENT_BOARD_USAGE_WARN_PERCENT=80
# The paths of edited files and the command text are kept for the timeline of an initiative's task.
# off drops both as they arrive and keeps no timeline file; full is the default.
#AGENT_BOARD_TASK_ACTIVITY=full
# More files whose content the changes of a task never show: name patterns with *, comma-separated.
#AGENT_BOARD_CHANGES_DENY=*.vault,private/
";

/// Writes the board service's unit, and creates its environment file when there is none.
/// An existing environment file is the user's and is never touched.
///
/// # Errors
///
/// Fails when a path cannot be written into a unit, nothing being written then, or when a
/// file cannot be read or written.
pub fn install(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    install_named(ctx, forwarding::install_name(Some(&ctx.home)))
}

/// As [`install`], with the files of an install that goes by `install_name`.
pub(super) fn install_named(
    ctx: &InstallContext,
    install_name: &str,
) -> Result<Vec<Action>, InstallError> {
    let env_file = ctx.env_file_path_of(install_name);
    let unit = unit_text(&ctx.repo_root, &env_file)?;
    let unit_path = ctx.unit_path_of(install_name);

    let unit_action = match text_file::read(&unit_path)? {
        Some(current) if current == unit => Action::UnitUnchanged { path: unit_path },
        Some(_) => {
            text_file::write(&unit_path, &unit)?;
            Action::UnitUpdated { path: unit_path }
        }
        None => {
            text_file::write(&unit_path, &unit)?;
            Action::UnitWritten { path: unit_path }
        }
    };
    let env_action = if text_file::create_new(&env_file, DEFAULT_ENV_FILE)? {
        Action::EnvFileCreated { path: env_file }
    } else {
        Action::EnvFileKept { path: env_file }
    };
    Ok(vec![unit_action, env_action])
}

/// The unit that runs the checkout's server.
///
/// `Restart=always` brings the server back after it exits cleanly, as it does for a shutdown
/// request. `StartLimitIntervalSec=0` stops systemd from giving up on a server that keeps
/// crashing, which would leave `systemctl --user start` refusing to start it.
pub(super) fn unit_text(repo_root: &Path, env_file: &Path) -> Result<String, InstallError> {
    let repo = unit_path_text(repo_root)?;
    let env_file = unit_path_text(env_file)?;
    Ok(format!(
        "\
[Unit]
Description=Claude Code agent-board
Documentation=file://{repo}/README.md
StartLimitIntervalSec=0

[Service]
Type=exec
EnvironmentFile=-{env_file}
ExecStart={repo}/bin/agent-board serve
Restart=always
RestartSec=1
StandardOutput=journal
StandardError=journal

[Install]
WantedBy=default.target
"
    ))
}

/// A path as a unit file reads it: `%` starts a specifier there, so it is doubled. Characters
/// that unit files split or unquote words at have no safe spelling here, so such a path is
/// refused.
fn unit_path_text(path: &Path) -> Result<String, InstallError> {
    let refused = || InstallError::UnitPath {
        path: path.to_path_buf(),
    };
    let text = path.to_str().ok_or_else(refused)?;
    if text
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '\\'))
    {
        return Err(refused());
    }
    Ok(text.replace('%', "%%"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    use super::super::test_support::{Fixture, unused_port};
    use super::*;

    fn unit_for(repo: &str, env_file: &str) -> String {
        format!(
            "\
[Unit]
Description=Claude Code agent-board
Documentation=file://{repo}/README.md
StartLimitIntervalSec=0

[Service]
Type=exec
EnvironmentFile=-{env_file}
ExecStart={repo}/bin/agent-board serve
Restart=always
RestartSec=1
StandardOutput=journal
StandardError=journal

[Install]
WantedBy=default.target
"
        )
    }

    fn lines(ctx: &InstallContext) -> Vec<String> {
        install(ctx)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn the_unit_names_the_checkout_and_the_environment_file() {
        let fixture = Fixture::bare(unused_port());
        let ctx = &fixture.ctx;

        assert_eq!(
            lines(ctx),
            [
                format!("wrote the board service unit {}", ctx.unit_path().display()),
                format!(
                    "created the board service's environment file {}",
                    ctx.env_file_path().display()
                ),
            ]
        );

        assert_eq!(
            fs::read_to_string(ctx.unit_path()).unwrap(),
            unit_for(
                &ctx.repo_root.display().to_string(),
                &ctx.env_file_path().display().to_string()
            )
        );
        assert_eq!(
            ctx.unit_path(),
            ctx.config_home.join("systemd/user/agent-board.service")
        );
        let mode = fs::metadata(ctx.unit_path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
    }

    #[test]
    fn percent_signs_are_doubled() {
        let mut fixture = Fixture::bare(unused_port());
        fixture.ctx.config_home = fixture.ctx.config_home.join("100%");
        let repo = fixture.ctx.repo_root.join("50%");
        fs::create_dir_all(&repo).unwrap();
        fixture.ctx.repo_root = repo;

        install(&fixture.ctx).unwrap();

        let repo = format!("{}/50%%", fixture.ctx.repo_root.parent().unwrap().display());
        let env_file = format!(
            "{}/100%%/agent-board/agent-board.env",
            fixture.ctx.config_home.parent().unwrap().display()
        );
        assert_eq!(
            fs::read_to_string(fixture.ctx.unit_path()).unwrap(),
            unit_for(&repo, &env_file)
        );
    }

    #[test]
    fn a_path_that_cannot_be_quoted_is_refused_and_nothing_is_written() {
        for bad in [
            "with space",
            "with\"quote",
            "with'quote",
            "with\\slash",
            "with\ttab",
        ] {
            let mut fixture = Fixture::bare(unused_port());
            fixture.ctx.repo_root = fixture.ctx.repo_root.join(bad);

            let error = install(&fixture.ctx).unwrap_err();

            assert!(
                matches!(&error, InstallError::UnitPath { path } if *path == fixture.ctx.repo_root),
                "{bad}: {error}"
            );
            assert!(!fixture.ctx.config_home.exists(), "{bad}");
        }

        let mut fixture = Fixture::bare(unused_port());
        fixture.ctx.config_home = fixture.ctx.config_home.join("my config");
        let error = install(&fixture.ctx).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "the path {} cannot be written into a systemd unit (it contains whitespace, a \
                 quote, a backslash or a control character); move the checkout or the \
                 configuration home to a plain path",
                fixture.ctx.env_file_path().display()
            )
        );
        assert!(!fixture.ctx.unit_path().exists());
    }

    #[test]
    fn a_path_that_is_not_utf8_is_refused() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let mut fixture = Fixture::bare(unused_port());
        fixture.ctx.repo_root = fixture.ctx.repo_root.join(OsStr::from_bytes(b"caf\xe9"));

        let error = install(&fixture.ctx).unwrap_err();

        assert!(matches!(error, InstallError::UnitPath { .. }), "{error}");
        assert!(!fixture.ctx.config_home.exists());
    }

    #[test]
    fn a_second_run_changes_nothing() {
        let fixture = Fixture::bare(unused_port());
        let ctx = &fixture.ctx;
        install(ctx).unwrap();

        assert_eq!(
            lines(ctx),
            [
                format!(
                    "the board service unit {} is up to date",
                    ctx.unit_path().display()
                ),
                format!(
                    "kept the board service's environment file {} as it is",
                    ctx.env_file_path().display()
                ),
            ]
        );
    }

    #[test]
    fn a_changed_unit_is_rewritten() {
        let fixture = Fixture::bare(unused_port());
        let ctx = &fixture.ctx;
        install(ctx).unwrap();
        let expected = fs::read_to_string(ctx.unit_path()).unwrap();
        fs::write(ctx.unit_path(), "[Service]\nRestart=no\n").unwrap();

        assert_eq!(
            lines(ctx)[0],
            format!(
                "updated the board service unit {}",
                ctx.unit_path().display()
            )
        );

        assert_eq!(fs::read_to_string(ctx.unit_path()).unwrap(), expected);
    }

    #[test]
    fn the_environment_file_is_created_with_the_default_text() {
        let fixture = Fixture::bare(unused_port());

        install(&fixture.ctx).unwrap();

        let text = fs::read_to_string(fixture.ctx.env_file_path()).unwrap();
        assert_eq!(text, DEFAULT_ENV_FILE);
        assert!(text.starts_with("# Settings of the board server that runs as"));
        assert!(
            text.lines()
                .all(|line| line.is_empty() || line.starts_with('#')),
            "every setting is commented out"
        );
    }

    #[test]
    fn the_default_environment_file_lists_the_usage_settings() {
        for line in [
            "#AGENT_BOARD_USAGE=1",
            "#AGENT_BOARD_USAGE_COMMAND=cswap",
            "#AGENT_BOARD_USAGE_REFRESH_MINUTES=5",
            "#AGENT_BOARD_USAGE_WARN_PERCENT=80",
        ] {
            assert!(DEFAULT_ENV_FILE.lines().any(|set| set == line), "{line}");
        }
    }

    #[test]
    fn the_default_environment_file_lists_the_settings_of_the_deploy_hub() {
        for line in [
            "#AGENT_BOARD_DEPLOY_HUB_DIRECTORY=",
            "#AGENT_BOARD_DEPLOY_HUB_LOCATION=cage",
            "#AGENT_BOARD_DEPLOY_HUB_MODE=auto",
            "#AGENT_BOARD_DEPLOY_HUB_MODEL=",
            "#AGENT_BOARD_DEPLOY_HUB_PROMPT=/deploy-hub",
            "#AGENT_BOARD_DEPLOY_HUB_WINDOW=off",
        ] {
            assert!(DEFAULT_ENV_FILE.lines().any(|set| set == line), "{line}");
        }
    }

    #[test]
    fn the_default_environment_file_lists_the_setting_of_the_window() {
        assert!(
            DEFAULT_ENV_FILE
                .lines()
                .any(|line| line == "#AGENT_BOARD_START_WINDOW=1")
        );
    }

    #[test]
    fn the_default_environment_file_lists_the_following_of_deployments() {
        assert!(
            DEFAULT_ENV_FILE
                .lines()
                .any(|line| line == "#AGENT_BOARD_DEPLOY_FOLLOW=1")
        );
    }

    #[test]
    fn the_default_environment_file_lists_the_task_activity_setting() {
        assert!(
            DEFAULT_ENV_FILE
                .lines()
                .any(|line| line == "#AGENT_BOARD_TASK_ACTIVITY=full")
        );
    }

    #[test]
    fn the_default_environment_file_lists_the_setting_of_denied_files() {
        assert!(
            DEFAULT_ENV_FILE
                .lines()
                .any(|line| line.starts_with("#AGENT_BOARD_CHANGES_DENY="))
        );
    }

    #[test]
    fn an_edited_environment_file_is_kept_byte_for_byte() {
        let fixture = Fixture::bare(unused_port());
        let path = fixture.ctx.env_file_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let edited = b"AGENT_BOARD_DEPLOY_OWNERS=me\n\xff no trailing newline";
        fs::write(&path, edited).unwrap();

        let lines = lines(&fixture.ctx);

        assert_eq!(
            lines[1],
            format!(
                "kept the board service's environment file {} as it is",
                path.display()
            )
        );
        assert_eq!(fs::read(&path).unwrap(), edited);
    }

    #[test]
    fn nothing_but_the_two_files_is_left_behind() {
        let fixture = Fixture::bare(unused_port());
        install(&fixture.ctx).unwrap();
        install(&fixture.ctx).unwrap();

        let names = |dir: &Path| {
            fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(fixture.ctx.unit_path().parent().unwrap()),
            ["agent-board.service"]
        );
        assert_eq!(
            names(fixture.ctx.env_file_path().parent().unwrap()),
            ["agent-board.env"]
        );
    }
}
