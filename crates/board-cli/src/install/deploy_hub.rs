//! Pointing the `deploy-hub` skill's text at this checkout's board command.

use super::{Action, InstallContext, InstallError, OLD_BOARD_COMMAND, text_file};

/// Replaces the board's old command in the `deploy-hub` skill with this checkout's board
/// command. The file is rewritten only if it changed.
///
/// # Errors
///
/// Fails when the skill file cannot be read or replaced.
pub fn update(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let path = ctx.deploy_hub_skill_path();
    let Some(text) = text_file::read(&path)? else {
        return Ok(vec![Action::DeployHubMissing { path }]);
    };

    let command = ctx.board_command();
    let action = if text.contains(OLD_BOARD_COMMAND) {
        text_file::replace(&path, &text.replace(OLD_BOARD_COMMAND, &command))?;
        Action::DeployHubUpdated { path, command }
    } else if text.contains(&command) {
        Action::DeployHubAlreadyCurrent { path, command }
    } else {
        Action::DeployHubNoBoardCommand { path }
    };
    Ok(vec![action])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::test_support::{DEPLOY_HUB_TEXT, Fixture, backdate, modified, unused_port};

    #[test]
    fn every_old_command_is_replaced() {
        let fixture = Fixture::prepared(unused_port());
        let command = fixture.ctx.board_command();

        let actions = update(&fixture.ctx).unwrap();

        let path = fixture.ctx.deploy_hub_skill_path();
        assert_eq!(
            actions,
            [Action::DeployHubUpdated {
                path: path.clone(),
                command: command.clone()
            }]
        );
        assert_eq!(
            actions[0].to_string(),
            format!("updated {} to name {command}", path.display())
        );
        assert_eq!(
            fixture.deploy_hub(),
            DEPLOY_HUB_TEXT.replace(OLD_BOARD_COMMAND, &command)
        );
        assert!(!fixture.deploy_hub().contains(OLD_BOARD_COMMAND));
    }

    #[test]
    fn a_second_run_reports_already_and_writes_nothing() {
        let fixture = Fixture::prepared(unused_port());
        update(&fixture.ctx).unwrap();
        let past = backdate(&fixture.ctx.deploy_hub_skill_path());

        let actions = update(&fixture.ctx).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!(
                "{} already names {}",
                fixture.ctx.deploy_hub_skill_path().display(),
                fixture.ctx.board_command()
            )
        );
        assert_eq!(modified(&fixture.ctx.deploy_hub_skill_path()), past);
    }

    #[test]
    fn a_skill_without_a_board_command_is_left_alone() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_deploy_hub("Nothing about the board here.\n");

        let actions = update(&fixture.ctx).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!(
                "{} has no board command to update",
                fixture.ctx.deploy_hub_skill_path().display()
            )
        );
        assert_eq!(fixture.deploy_hub(), "Nothing about the board here.\n");
    }

    #[test]
    fn a_missing_skill_is_skipped() {
        let fixture = Fixture::bare(unused_port());

        let actions = update(&fixture.ctx).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!(
                "no deploy-hub skill at {}; skipped",
                fixture.ctx.deploy_hub_skill_path().display()
            )
        );
        assert!(!fixture.ctx.deploy_hub_skill_path().exists());
    }
}
