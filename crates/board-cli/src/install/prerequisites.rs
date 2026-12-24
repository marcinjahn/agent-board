//! Checking that the host can run the board service, before anything is changed.

use super::{Action, InstallContext, InstallError};
use crate::service::SystemctlError;

/// Checks that systemd answers `systemctl --user`.
///
/// # Errors
///
/// Fails with [`InstallError::SystemdUserUnavailable`].
pub fn check(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    ctx.systemctl
        .show_environment()
        .map_err(|error| InstallError::SystemdUserUnavailable {
            detail: match error {
                SystemctlError::NotRunnable { .. } => "systemctl is not installed".to_owned(),
                SystemctlError::Failed { detail, .. } => detail,
            },
        })?;
    Ok(vec![Action::SystemdUserAvailable])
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
    fn available_systemd_is_reported() {
        let fixture = Fixture::bare(unused_port());

        assert_eq!(
            lines(&fixture.ctx).unwrap(),
            ["systemd user services are available"]
        );
        assert_eq!(fixture.systemctl_calls(), ["--user show-environment"]);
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
        assert!(fs::symlink_metadata(fixture.ctx.skill_link()).is_err());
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
