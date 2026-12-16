//! Checking that the host can run the board service, before anything is changed.

use std::io;
use std::process::{Command, Stdio};

use super::{Action, InstallContext, InstallError};
use crate::service::SystemctlError;

/// Checks that tmux runs and that systemd answers `systemctl --user`.
///
/// # Errors
///
/// Fails with [`InstallError::TmuxMissing`] or [`InstallError::SystemdUserUnavailable`].
pub fn check(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let version = tmux_version(ctx).map_err(|detail| InstallError::TmuxMissing { detail })?;
    ctx.systemctl
        .show_environment()
        .map_err(|error| InstallError::SystemdUserUnavailable {
            detail: match error {
                SystemctlError::NotRunnable { .. } => "systemctl is not installed".to_owned(),
                SystemctlError::Failed { detail, .. } => detail,
            },
        })?;
    Ok(vec![
        Action::TmuxFound { version },
        Action::SystemdUserAvailable,
    ])
}

/// The output of `tmux -V`, or what is wrong with tmux.
fn tmux_version(ctx: &InstallContext) -> Result<String, String> {
    let output = Command::new(&ctx.tmux)
        .arg("-V")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "tmux is not installed".to_owned(),
            _ => format!("cannot run {}: {error}", ctx.tmux.display()),
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
    }
    let last_line = String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(str::to_owned);
    Err(last_line.unwrap_or_else(|| match output.status.code() {
        Some(code) => format!("tmux -V exited with status {code}"),
        None => "tmux -V was killed by a signal".to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::run;
    use super::super::test_support::{Fixture, unused_port};
    use super::*;

    fn lines(ctx: &InstallContext) -> Result<Vec<String>, InstallError> {
        Ok(check(ctx)?.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn both_programs_present_are_reported() {
        let fixture = Fixture::bare(unused_port());

        assert_eq!(
            lines(&fixture.ctx).unwrap(),
            [
                "tmux found: tmux 3.4",
                "systemd user services are available"
            ]
        );
        assert_eq!(fixture.systemctl_calls(), ["--user show-environment"]);
    }

    #[test]
    fn missing_tmux_stops_the_run_before_anything_is_changed() {
        let mut fixture = Fixture::bare(unused_port());
        fixture.remove_tmux();
        let before = fs::read_dir(&fixture.ctx.home).unwrap().count();

        let error = run(&fixture.ctx).unwrap_err();

        assert!(matches!(error, InstallError::TmuxMissing { .. }), "{error}");
        assert_eq!(
            error.to_string(),
            "tmux is not available (tmux is not installed); install the tmux package, then run \
             install again"
        );
        assert_eq!(fs::read_dir(&fixture.ctx.home).unwrap().count(), before);
        assert!(fs::symlink_metadata(fixture.ctx.skill_dir()).is_err());
        assert!(!fixture.ctx.config_home.exists());
        assert_eq!(fixture.systemctl_calls(), Vec::<String>::new());
    }

    #[test]
    fn a_failing_tmux_reports_its_last_stderr_line() {
        let fixture = Fixture::bare(unused_port());
        fixture.fail_tmux("tmux: bad library");

        let error = lines(&fixture.ctx).unwrap_err();

        assert_eq!(
            error.to_string(),
            "tmux is not available (tmux: bad library); install the tmux package, then run \
             install again"
        );
    }

    #[test]
    fn a_failing_tmux_without_stderr_reports_its_status() {
        let fixture = Fixture::bare(unused_port());
        fixture.fail_tmux("");

        let error = lines(&fixture.ctx).unwrap_err();

        assert!(
            error.to_string().contains("(tmux -V exited with status 1)"),
            "{error}"
        );
    }

    #[test]
    fn unavailable_systemd_stops_the_run_before_anything_is_changed() {
        let mut fixture = Fixture::bare(unused_port());
        fixture.fail_systemctl("Failed to connect to bus: No medium found");

        let error = run(&fixture.ctx).unwrap_err();

        assert!(
            matches!(error, InstallError::SystemdUserUnavailable { .. }),
            "{error}"
        );
        assert_eq!(
            error.to_string(),
            "systemd user services are not available (Failed to connect to bus: No medium \
             found); the board server runs as a systemd user service, so install systemd and \
             make sure `systemctl --user` works in your session, then run install again"
        );
        assert!(fs::symlink_metadata(fixture.ctx.skill_dir()).is_err());
        assert!(!fixture.ctx.config_home.exists());
    }

    #[test]
    fn a_missing_systemctl_is_reported_as_not_installed() {
        let mut fixture = Fixture::bare(unused_port());
        fixture.remove_systemctl();

        let error = lines(&fixture.ctx).unwrap_err();

        assert!(
            error.to_string().starts_with(
                "systemd user services are not available (systemctl is not installed); "
            ),
            "{error}"
        );
    }
}
