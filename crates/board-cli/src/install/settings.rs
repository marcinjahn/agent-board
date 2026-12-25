//! Taking the board's session hooks out of the Claude Code user settings, where earlier versions
//! of `install` and the skill before them put them.

use std::fmt;
use std::path::Path;

use serde_json::Value;

use super::{Action, InstallContext, InstallError, text_file};

/// One of the board's session hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    /// Linked a resumed session again.
    Relink,
    /// Marked a session as ended.
    Ended,
    /// Reported every session start to the board.
    Register,
    /// Gave every session its board instruction.
    Instruction,
}

impl Hook {
    const ALL: [Self; 4] = [Self::Relink, Self::Ended, Self::Register, Self::Instruction];

    /// The `session-board` subcommand the hook ran.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Relink => "relink",
            Self::Ended => "ended",
            Self::Register => "register",
            Self::Instruction => "instruction",
        }
    }

    /// The settings key of the hook event the command was put under.
    const fn event(self) -> &'static str {
        match self {
            Self::Ended => "SessionEnd",
            Self::Relink | Self::Register | Self::Instruction => "SessionStart",
        }
    }

    /// What followed the program in the hook's command.
    const fn arguments(self) -> &'static str {
        match self {
            Self::Relink => "relink",
            Self::Ended => "ended",
            Self::Register => "register >/dev/null 2>&1 || true",
            Self::Instruction => "instruction 2>/dev/null || true",
        }
    }
}

impl fmt::Display for Hook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Every way a hook command has named the program: through the skill link, and in the checkout,
/// each `~`-relative where it can be, and absolute.
/// The program names are the ones those versions wrote, from before the board was renamed: they are
/// matched to remove the entries and are never used to run anything.
fn programs(ctx: &InstallContext) -> Vec<String> {
    let in_checkout = ctx.repo_root.join("bin/session-board");
    let mut programs = vec![
        "~/.claude/skills/board/bin/session-board".to_owned(),
        format!("{}/bin/session-board", ctx.skill_link().display()),
        in_checkout.display().to_string(),
    ];
    if let Ok(relative) = in_checkout.strip_prefix(&ctx.home) {
        programs.push(format!("~/{}", relative.display()));
    }
    programs
}

/// Removes the board's hooks from the settings, leaving everything else as it is. The file is
/// rewritten only if a hook was removed.
///
/// # Errors
///
/// Fails, changing nothing, when the settings file cannot be read, is not valid JSON, or cannot
/// be replaced.
pub fn remove_hooks(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let path = ctx.settings_path();
    let Some(original) = text_file::read(&path)? else {
        return Ok(vec![Action::NoHooksToRemove { path }]);
    };
    let mut settings: Value =
        serde_json::from_str(&original).map_err(|source| InstallError::SettingsInvalid {
            path: path.clone(),
            source,
        })?;

    let programs = programs(ctx);
    let mut actions = Vec::new();
    for hook in Hook::ALL {
        actions.extend(
            take(&mut settings, hook, &programs)
                .into_iter()
                .map(|command| Action::HookRemoved {
                    hook,
                    path: path.clone(),
                    command,
                }),
        );
    }
    if actions.is_empty() {
        return Ok(vec![Action::NoHooksToRemove { path }]);
    }
    write_settings(&path, &original, &settings)?;
    Ok(actions)
}

/// Removes every hook under the hook's event that runs its command with one of `programs`, then
/// the entries and the event that this leaves empty. Returns the removed commands.
fn take(settings: &mut Value, hook: Hook, programs: &[String]) -> Vec<String> {
    let mut removed = Vec::new();
    let Some(events) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return removed;
    };
    let Some(entries) = events.get_mut(hook.event()).and_then(Value::as_array_mut) else {
        return removed;
    };
    let commands: Vec<String> = programs
        .iter()
        .map(|program| format!("{program} {}", hook.arguments()))
        .collect();

    entries.retain_mut(|entry| {
        let Some(hooks) = entry.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        let removed_before = removed.len();
        hooks.retain(|candidate| {
            let command = candidate.get("command").and_then(Value::as_str);
            match command.filter(|command| commands.iter().any(|board| board == command)) {
                Some(command) => {
                    removed.push(command.to_owned());
                    false
                }
                None => true,
            }
        });
        !hooks.is_empty() || removed.len() == removed_before
    });
    if entries.is_empty() && !removed.is_empty() {
        // `remove` would move the last event into this one's place.
        events.shift_remove(hook.event());
    }
    removed
}

/// Replaces the settings file with `settings`, formatted the way Claude Code writes it.
fn write_settings(path: &Path, original: &str, settings: &Value) -> Result<(), InstallError> {
    // The alternate form pretty-prints with two spaces.
    let mut text = format!("{settings:#}");
    if original.ends_with('\n') {
        text.push('\n');
    }
    text_file::replace(path, &text)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use serde_json::json;

    use super::*;
    use crate::install::test_support::{
        Fixture, OLD_COMMAND, backdate, modified, settings_text, unused_port,
    };

    /// [`settings_text`] without the board's two hooks.
    const WITHOUT_BOARD_HOOKS: &str = r#"{
  "$schema": "https://json.schemastore.org/claude-code-settings.json",
  "model": "opus",
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "~/bin/other-start",
            "timeout": 5
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "~/.claude/skills/board/bin/session-board stop-like"
          }
        ]
      }
    ]
  },
  "permissions": {
    "allow": [
      "Bash(ls:*)"
    ]
  }
}
"#;

    fn lines(actions: &[Action]) -> Vec<String> {
        actions.iter().map(ToString::to_string).collect()
    }

    fn removed_line(fixture: &Fixture, hook: &str, command: &str) -> String {
        format!(
            "removed the {hook} hook from {}: {command}",
            fixture.ctx.settings_path().display()
        )
    }

    fn nothing_line(fixture: &Fixture) -> String {
        format!(
            "no board hooks to remove in {}",
            fixture.ctx.settings_path().display()
        )
    }

    fn hook(command: &str) -> Value {
        json!({"type": "command", "command": command, "timeout": 5})
    }

    fn claude_code_text(settings: &Value) -> String {
        format!("{settings:#}\n")
    }

    /// The four commands an install wrote for `program`, with the name of each hook.
    fn board_commands(program: &str) -> [(&'static str, String); 4] {
        [
            ("relink", format!("{program} relink")),
            ("ended", format!("{program} ended")),
            (
                "register",
                format!("{program} register >/dev/null 2>&1 || true"),
            ),
            (
                "instruction",
                format!("{program} instruction 2>/dev/null || true"),
            ),
        ]
    }

    fn spellings(fixture: &Fixture) -> [String; 4] {
        let home = fixture.ctx.home.display();
        [
            OLD_COMMAND.to_owned(),
            format!("{home}/.claude/skills/board/bin/session-board"),
            "~/code/board/bin/session-board".to_owned(),
            format!("{home}/code/board/bin/session-board"),
        ]
    }

    #[test]
    fn all_four_hooks_go_in_every_spelling_and_the_foreign_ones_beside_them_stay() {
        for index in 0..4 {
            let fixture = Fixture::bare(unused_port());
            let program = spellings(&fixture)[index].clone();
            let commands = board_commands(&program);
            let [(_, relink), (_, ended), (_, register), (_, instruction)] = &commands;
            fixture.write_settings(&claude_code_text(&json!({
                "hooks": {
                    "SessionStart": [
                        {"matcher": "resume", "hooks": [hook("~/first"), hook(relink)]},
                        {"hooks": [hook(register)]},
                        {"hooks": [hook(instruction), hook("~/last")]},
                    ],
                    "SessionEnd": [{"hooks": [hook(ended), hook("~/bye")]}],
                },
                "model": "opus",
            })));

            let actions = remove_hooks(&fixture.ctx).unwrap();

            assert_eq!(
                lines(&actions),
                commands
                    .clone()
                    .map(|(name, command)| removed_line(&fixture, name, &command)),
                "{program}"
            );
            assert_eq!(
                fixture.settings(),
                claude_code_text(&json!({
                    "hooks": {
                        "SessionStart": [
                            {"matcher": "resume", "hooks": [hook("~/first")]},
                            {"hooks": [hook("~/last")]},
                        ],
                        "SessionEnd": [{"hooks": [hook("~/bye")]}],
                    },
                    "model": "opus",
                })),
                "{program}"
            );
        }
    }

    #[test]
    fn a_checkout_outside_the_home_directory_is_recognised_by_its_absolute_path() {
        let fixture = Fixture::with_checkout_outside_home(unused_port());
        let program = format!("{}/bin/session-board", fixture.ctx.repo_root.display());
        fixture.write_settings(&settings_text(&program));

        remove_hooks(&fixture.ctx).unwrap();

        assert_eq!(fixture.settings(), WITHOUT_BOARD_HOOKS);
    }

    #[test]
    fn an_emptied_entry_and_event_go_and_every_other_key_keeps_its_place() {
        let fixture = Fixture::bare(unused_port());
        let [_, (_, ended), ..] = board_commands(OLD_COMMAND);
        fixture.write_settings(&claude_code_text(&json!({
            "first": 1,
            "hooks": {
                "PreToolUse": [],
                "SessionEnd": [{"matcher": "clear", "hooks": [hook(&ended)]}],
                "Stop": [{"hooks": []}],
                "Notification": [{"hooks": [hook("~/notify")]}],
            },
            "last": {"z": true, "a": null},
        })));

        remove_hooks(&fixture.ctx).unwrap();

        assert_eq!(
            fixture.settings(),
            claude_code_text(&json!({
                "first": 1,
                "hooks": {
                    "PreToolUse": [],
                    "Stop": [{"hooks": []}],
                    "Notification": [{"hooks": [hook("~/notify")]}],
                },
                "last": {"z": true, "a": null},
            }))
        );
    }

    #[test]
    fn a_hook_that_only_resembles_one_of_the_board_stays_and_nothing_is_written() {
        let fixture = Fixture::bare(unused_port());
        // `ended` is under another event than the one it was put under.
        let resembling = [
            format!("{OLD_COMMAND} relinked"),
            format!("{OLD_COMMAND} relink --verbose"),
            format!("env {OLD_COMMAND} relink"),
            format!("{OLD_COMMAND} register"),
            format!("{OLD_COMMAND} instruction >/dev/null"),
            format!("{OLD_COMMAND} ended"),
            "~/elsewhere/bin/session-board relink".to_owned(),
            "session-board relink".to_owned(),
        ];
        let text = claude_code_text(&json!({
            "hooks": {"SessionStart": [{"hooks": resembling.map(|command| hook(&command))}]},
        }));
        fixture.write_settings(&text);
        let past = backdate(&fixture.ctx.settings_path());

        let actions = remove_hooks(&fixture.ctx).unwrap();

        assert_eq!(lines(&actions), [nothing_line(&fixture)]);
        assert_eq!(fixture.settings(), text);
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn a_second_run_finds_nothing_to_remove_and_writes_nothing() {
        let fixture = Fixture::prepared(unused_port());
        let actions = remove_hooks(&fixture.ctx).unwrap();
        assert_eq!(
            lines(&actions),
            [
                removed_line(&fixture, "relink", &format!("{OLD_COMMAND} relink")),
                removed_line(&fixture, "ended", &format!("{OLD_COMMAND} ended")),
            ]
        );
        assert_eq!(fixture.settings(), WITHOUT_BOARD_HOOKS);
        let past = backdate(&fixture.ctx.settings_path());

        let actions = remove_hooks(&fixture.ctx).unwrap();

        assert_eq!(lines(&actions), [nothing_line(&fixture)]);
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn no_settings_file_is_nothing_to_remove() {
        let fixture = Fixture::bare(unused_port());

        let actions = remove_hooks(&fixture.ctx).unwrap();

        assert_eq!(lines(&actions), [nothing_line(&fixture)]);
        assert!(!fixture.ctx.settings_path().exists());
    }

    #[test]
    fn settings_of_an_unexpected_shape_are_left_as_they_are() {
        for text in [
            "[]",
            "{\"hooks\": []}",
            "{\"hooks\": {\"SessionStart\": {}, \"SessionEnd\": [null, {\"hooks\": {}}]}}",
        ] {
            let fixture = Fixture::bare(unused_port());
            fixture.write_settings(text);

            let actions = remove_hooks(&fixture.ctx).unwrap();

            assert_eq!(lines(&actions), [nothing_line(&fixture)], "{text}");
            assert_eq!(fixture.settings(), text);
        }
    }

    #[test]
    fn invalid_json_is_refused_with_its_path_and_left_as_it_is() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings("{\"hooks\": ");

        let error = remove_hooks(&fixture.ctx).unwrap_err();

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
    fn the_trailing_newline_is_kept_exactly_when_there_was_one() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings(settings_text(OLD_COMMAND).trim_end());

        remove_hooks(&fixture.ctx).unwrap();

        assert_eq!(fixture.settings(), WITHOUT_BOARD_HOOKS.trim_end());
    }

    #[test]
    fn permissions_are_kept() {
        let fixture = Fixture::prepared(unused_port());
        let path = fixture.ctx.settings_path();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        remove_hooks(&fixture.ctx).unwrap();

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

        remove_hooks(&fixture.ctx).unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), WITHOUT_BOARD_HOOKS);
    }
}
