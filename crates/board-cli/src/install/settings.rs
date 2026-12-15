//! Repointing the board's session hooks in the Claude Code user settings.

use std::fmt;

use serde_json::Value;

use super::{Action, InstallContext, InstallError, text_file};

/// One of the board's session hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    /// Runs when a session starts after a resume.
    Relink,
    /// Runs when a session ends.
    Ended,
}

impl Hook {
    const ALL: [Self; 2] = [Self::Relink, Self::Ended];

    /// The `session-board` subcommand the hook runs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Relink => "relink",
            Self::Ended => "ended",
        }
    }

    /// The settings key of the hook event the command is registered under.
    const fn event(self) -> &'static str {
        match self {
            Self::Relink => "SessionStart",
            Self::Ended => "SessionEnd",
        }
    }
}

impl fmt::Display for Hook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Repointed,
    AlreadyRepointed,
    NotFound,
}

/// Points the `relink` and `ended` hooks at this checkout's board command, leaving the rest
/// of the settings as they are. The file is rewritten only if a hook changed.
///
/// # Errors
///
/// Fails, changing nothing, when the settings file is missing, is not valid JSON, or cannot
/// be replaced.
pub fn repoint_hooks(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let path = ctx.settings_path();
    let original = text_file::read(&path)?
        .ok_or_else(|| InstallError::SettingsMissing { path: path.clone() })?;
    let mut settings: Value =
        serde_json::from_str(&original).map_err(|source| InstallError::SettingsInvalid {
            path: path.clone(),
            source,
        })?;

    let outcomes = Hook::ALL.map(|hook| (hook, repoint(&mut settings, hook, ctx)));
    if outcomes
        .iter()
        .any(|&(_, outcome)| outcome == Outcome::Repointed)
    {
        // The alternate form pretty-prints with two spaces, the way Claude Code writes the file.
        let mut text = format!("{settings:#}");
        if original.ends_with('\n') {
            text.push('\n');
        }
        text_file::replace(&path, &text)?;
    }

    let command = ctx.board_command();
    Ok(outcomes
        .into_iter()
        .map(|(hook, outcome)| match outcome {
            Outcome::Repointed => Action::HookRepointed {
                hook,
                path: path.clone(),
                command: command.clone(),
            },
            Outcome::AlreadyRepointed => Action::HookAlreadyRepointed {
                hook,
                path: path.clone(),
                command: command.clone(),
            },
            Outcome::NotFound => Action::HookNotFound {
                hook,
                path: path.clone(),
            },
        })
        .collect())
}

fn repoint(settings: &mut Value, hook: Hook, ctx: &InstallContext) -> Outcome {
    let new = format!("{} {hook}", ctx.board_command());
    let old = ctx
        .old_board_commands()
        .map(|command| format!("{command} {hook}"));

    let mut outcome = Outcome::NotFound;
    for slot in commands(settings, hook.event()) {
        let Some(command) = slot.as_str() else {
            continue;
        };
        if command == new {
            if outcome == Outcome::NotFound {
                outcome = Outcome::AlreadyRepointed;
            }
        } else if old.iter().any(|old| old == command) {
            *slot = Value::String(new.clone());
            outcome = Outcome::Repointed;
        }
    }
    outcome
}

/// The `command` values of every hook registered under the event.
fn commands<'a>(settings: &'a mut Value, event: &str) -> impl Iterator<Item = &'a mut Value> {
    settings
        .get_mut("hooks")
        .and_then(|hooks| hooks.get_mut(event))
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get_mut("hooks")?.as_array_mut())
        .flatten()
        .filter_map(|hook| hook.get_mut("command"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;
    use crate::install::test_support::{
        Fixture, OLD_COMMAND, backdate, modified, settings_text, unused_port,
    };

    fn lines(actions: &[Action]) -> Vec<String> {
        actions.iter().map(ToString::to_string).collect()
    }

    fn repoint_lines(fixture: &Fixture, command: &str) -> Vec<String> {
        let path = fixture.ctx.settings_path().display().to_string();
        vec![
            format!("repointed the relink hook in {path} to {command} relink"),
            format!("repointed the ended hook in {path} to {command} ended"),
        ]
    }

    #[test]
    fn both_hooks_are_repointed_and_nothing_else_changes() {
        let fixture = Fixture::prepared(unused_port());
        let command = fixture.ctx.board_command();

        let actions = repoint_hooks(&fixture.ctx).unwrap();

        assert_eq!(lines(&actions), repoint_lines(&fixture, &command));
        assert_eq!(fixture.settings(), settings_text(&command));
    }

    #[test]
    fn other_hooks_and_settings_keep_their_values_and_order() {
        let fixture = Fixture::prepared(unused_port());
        let before: Value = serde_json::from_str(&fixture.settings()).unwrap();

        repoint_hooks(&fixture.ctx).unwrap();

        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        for pointer in [
            "/$schema",
            "/model",
            "/permissions",
            "/hooks/Stop",
            "/hooks/SessionStart/0",
        ] {
            assert_eq!(after.pointer(pointer), before.pointer(pointer), "{pointer}");
        }
        let keys = |value: &Value| {
            value
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&after), keys(&before));
        assert_eq!(keys(&after["hooks"]), keys(&before["hooks"]));
        assert_eq!(
            after["hooks"]["SessionStart"][1]["matcher"],
            before["hooks"]["SessionStart"][1]["matcher"]
        );
    }

    #[test]
    fn a_second_run_reports_already_and_writes_nothing() {
        let fixture = Fixture::prepared(unused_port());
        repoint_hooks(&fixture.ctx).unwrap();
        let past = backdate(&fixture.ctx.settings_path());
        let command = fixture.ctx.board_command();
        let path = fixture.ctx.settings_path().display().to_string();

        let actions = repoint_hooks(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [
                format!("the relink hook in {path} already runs {command} relink"),
                format!("the ended hook in {path} already runs {command} ended"),
            ]
        );
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn the_expanded_old_command_is_recognised() {
        let fixture = Fixture::bare(unused_port());
        let expanded = format!(
            "{}/.claude/skills/board/bin/session-board",
            fixture.ctx.home.display()
        );
        fixture.write_settings(&settings_text(&expanded));
        let command = fixture.ctx.board_command();

        let actions = repoint_hooks(&fixture.ctx).unwrap();

        assert_eq!(lines(&actions), repoint_lines(&fixture, &command));
        assert_eq!(fixture.settings(), settings_text(&command));
    }

    #[test]
    fn a_missing_hook_is_reported_and_the_other_is_still_repointed() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings(&settings_text(OLD_COMMAND).replace(" relink", " relinked"));
        let command = fixture.ctx.board_command();
        let path = fixture.ctx.settings_path().display().to_string();

        let actions = repoint_hooks(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [
                format!("no relink hook found in {path}; nothing changed for it"),
                format!("repointed the ended hook in {path} to {command} ended"),
            ]
        );
        assert!(
            fixture
                .settings()
                .contains(&format!("{OLD_COMMAND} relinked"))
        );
        assert!(fixture.settings().contains(&format!("{command} ended")));
    }

    #[test]
    fn settings_without_the_hooks_are_not_rewritten() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings("{\"model\":\"opus\"}");
        let past = backdate(&fixture.ctx.settings_path());
        let path = fixture.ctx.settings_path().display().to_string();

        let actions = repoint_hooks(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [
                format!("no relink hook found in {path}; nothing changed for it"),
                format!("no ended hook found in {path}; nothing changed for it"),
            ]
        );
        assert_eq!(fixture.settings(), "{\"model\":\"opus\"}");
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn invalid_json_is_refused_without_a_change() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings("{\"hooks\": ");

        let error = repoint_hooks(&fixture.ctx).unwrap_err();

        assert!(
            matches!(error, InstallError::SettingsInvalid { .. }),
            "{error}"
        );
        assert!(
            error
                .to_string()
                .contains(&fixture.ctx.settings_path().display().to_string())
        );
        assert_eq!(fixture.settings(), "{\"hooks\": ");
    }

    #[test]
    fn a_missing_settings_file_is_an_error_naming_it() {
        let fixture = Fixture::bare(unused_port());

        let error = repoint_hooks(&fixture.ctx).unwrap_err();

        assert!(
            matches!(error, InstallError::SettingsMissing { .. }),
            "{error}"
        );
        assert!(
            error
                .to_string()
                .contains(&fixture.ctx.settings_path().display().to_string())
        );
        assert!(!fixture.ctx.settings_path().exists());
    }

    #[test]
    fn the_trailing_newline_is_kept_exactly_when_there_was_one() {
        let with = Fixture::bare(unused_port());
        with.write_settings(&settings_text(OLD_COMMAND));
        repoint_hooks(&with.ctx).unwrap();
        assert!(with.settings().ends_with("}\n"));

        let without = Fixture::bare(unused_port());
        without.write_settings(settings_text(OLD_COMMAND).trim_end());
        repoint_hooks(&without.ctx).unwrap();
        assert!(without.settings().ends_with('}'));
    }

    #[test]
    fn permissions_are_kept() {
        let fixture = Fixture::prepared(unused_port());
        let path = fixture.ctx.settings_path();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        repoint_hooks(&fixture.ctx).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn a_symlinked_settings_file_stays_a_link() {
        let fixture = Fixture::prepared(unused_port());
        let link = fixture.ctx.settings_path();
        let target = fixture.ctx.home.join("dotfiles-settings.json");
        fs::rename(&link, &target).unwrap();
        symlink(&target, &link).unwrap();

        repoint_hooks(&fixture.ctx).unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        let command = fixture.ctx.board_command();
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            settings_text(&command)
        );
    }
}
