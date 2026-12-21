//! The board's session hooks in the Claude Code user settings.

use std::fmt;
use std::path::Path;

use serde_json::{Map, Value, json};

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

/// How long Claude Code lets the registration hook run, in seconds.
const REGISTER_HOOK_TIMEOUT: u64 = 10;

/// How long Claude Code lets the instruction hook run, in seconds.
const INSTRUCTION_HOOK_TIMEOUT: u64 = 5;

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
    let (original, mut settings) = read_settings(&path)?;

    let outcomes = Hook::ALL.map(|hook| (hook, repoint(&mut settings, hook, ctx)));
    if outcomes
        .iter()
        .any(|&(_, outcome)| outcome == Outcome::Repointed)
    {
        write_settings(&path, &original, &settings)?;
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

/// Adds the hook that reports every session start to the board, unless some `SessionStart` hook
/// already runs the same command. The file is rewritten only if the hook was added.
///
/// # Errors
///
/// Fails, changing nothing, when the settings file is missing, is not valid JSON, has a
/// `hooks` that is not an object or a `SessionStart` that is not an array, or cannot be
/// replaced.
pub fn add_register_hook(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let path = ctx.settings_path();
    let command = format!("{} register >/dev/null 2>&1 || true", ctx.board_command());
    let added = add_session_start_hook(&path, &command, REGISTER_HOOK_TIMEOUT)?;
    Ok(vec![if added {
        Action::RegisterHookAdded { path, command }
    } else {
        Action::RegisterHookAlreadyPresent { path, command }
    }])
}

/// Adds the hook that gives every session its board instruction, unless some `SessionStart`
/// hook already runs the same command. The file is rewritten only if the hook was added.
///
/// The instruction goes to the session on stdout, so only stderr is discarded. The hook ends
/// quietly and successfully when the board has no binary yet or an older one that does not
/// know the subcommand.
///
/// # Errors
///
/// As [`add_register_hook`].
pub fn add_instruction_hook(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let path = ctx.settings_path();
    let command = instruction_command(ctx);
    let added = add_session_start_hook(&path, &command, INSTRUCTION_HOOK_TIMEOUT)?;
    Ok(vec![if added {
        Action::InstructionHookAdded { path, command }
    } else {
        Action::InstructionHookAlreadyPresent { path, command }
    }])
}

fn instruction_command(ctx: &InstallContext) -> String {
    format!("{} instruction 2>/dev/null || true", ctx.board_command())
}

/// Appends a `SessionStart` hook without a matcher that runs `command`, unless a hook under any
/// matcher already runs exactly it. Returns whether the hook was added; the file is rewritten
/// only then.
fn add_session_start_hook(path: &Path, command: &str, timeout: u64) -> Result<bool, InstallError> {
    let (original, mut settings) = read_settings(path)?;
    let entries = session_start_entries(&mut settings, path)?;
    if runs_command(entries, command) {
        return Ok(false);
    }
    entries.push(json!({
        "hooks": [{"type": "command", "command": command, "timeout": timeout}]
    }));
    write_settings(path, &original, &settings)?;
    Ok(true)
}

fn read_settings(path: &Path) -> Result<(String, Value), InstallError> {
    let original = text_file::read(path)?.ok_or_else(|| InstallError::SettingsMissing {
        path: path.to_path_buf(),
    })?;
    let settings =
        serde_json::from_str(&original).map_err(|source| InstallError::SettingsInvalid {
            path: path.to_path_buf(),
            source,
        })?;
    Ok((original, settings))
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

/// The `SessionStart` hook entries, created along with `hooks` when the settings have none.
fn session_start_entries<'a>(
    settings: &'a mut Value,
    path: &Path,
) -> Result<&'a mut Vec<Value>, InstallError> {
    let unexpected = |found: &'static str| InstallError::SettingsUnexpectedShape {
        path: path.to_path_buf(),
        found,
    };
    settings
        .as_object_mut()
        .ok_or_else(|| unexpected("settings that are not an object"))?
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| unexpected("a `hooks` that is not an object"))?
        .entry("SessionStart")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| unexpected("a `SessionStart` that is not an array"))
}

fn runs_command(entries: &[Value], command: &str) -> bool {
    entries
        .iter()
        .filter_map(|entry| entry.get("hooks")?.as_array())
        .flatten()
        .filter_map(|hook| hook.get("command")?.as_str())
        .any(|candidate| candidate == command)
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

    fn register_command(fixture: &Fixture) -> String {
        format!(
            "{} register >/dev/null 2>&1 || true",
            fixture.ctx.board_command()
        )
    }

    fn register_entry(command: &str) -> Value {
        json!({"hooks": [{"type": "command", "command": command, "timeout": 10}]})
    }

    #[test]
    fn the_register_hook_is_added_once_and_the_rest_of_the_file_is_unchanged() {
        let fixture = Fixture::prepared(unused_port());
        let before: Value = serde_json::from_str(&fixture.settings()).unwrap();
        let command = register_command(&fixture);
        let path = fixture.ctx.settings_path().display().to_string();

        let actions = add_register_hook(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [format!("added the register hook to {path}: {command}")]
        );
        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        assert_eq!(
            after.pointer("/hooks/SessionStart/2"),
            Some(&register_entry(&command))
        );
        assert_eq!(after["hooks"]["SessionStart"].as_array().unwrap().len(), 3);
        for pointer in [
            "/$schema",
            "/model",
            "/permissions",
            "/hooks/Stop",
            "/hooks/SessionEnd",
            "/hooks/SessionStart/0",
            "/hooks/SessionStart/1",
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
    }

    #[test]
    fn a_second_run_reports_the_register_hook_and_writes_nothing() {
        let fixture = Fixture::prepared(unused_port());
        add_register_hook(&fixture.ctx).unwrap();
        let written = fixture.settings();
        let past = backdate(&fixture.ctx.settings_path());
        let command = register_command(&fixture);
        let path = fixture.ctx.settings_path().display().to_string();

        let actions = add_register_hook(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [format!(
                "the register hook in {path} already runs {command}"
            )]
        );
        assert_eq!(fixture.settings(), written);
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn a_register_hook_under_a_matcher_counts_as_present() {
        let fixture = Fixture::bare(unused_port());
        let command = register_command(&fixture);
        let text = settings_text(OLD_COMMAND).replace(&format!("{OLD_COMMAND} relink"), &command);
        fixture.write_settings(&text);
        let past = backdate(&fixture.ctx.settings_path());

        let actions = add_register_hook(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [format!(
                "the register hook in {} already runs {command}",
                fixture.ctx.settings_path().display()
            )]
        );
        assert_eq!(fixture.settings(), text);
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn another_board_checkouts_register_hook_does_not_count_as_present() {
        let fixture = Fixture::bare(unused_port());
        let other = "~/elsewhere/bin/session-board register >/dev/null 2>&1 || true";
        fixture.write_settings(
            &settings_text(OLD_COMMAND).replace(&format!("{OLD_COMMAND} relink"), other),
        );

        add_register_hook(&fixture.ctx).unwrap();

        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        assert_eq!(after["hooks"]["SessionStart"].as_array().unwrap().len(), 3);
        assert_eq!(
            after["hooks"]["SessionStart"][1]["hooks"][0]["command"],
            other
        );
    }

    #[test]
    fn settings_without_hooks_get_them_created() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings("{\"model\":\"opus\"}\n");
        let command = register_command(&fixture);

        add_register_hook(&fixture.ctx).unwrap();

        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        assert_eq!(
            after,
            json!({"model": "opus", "hooks": {"SessionStart": [register_entry(&command)]}})
        );
    }

    #[test]
    fn hooks_without_a_session_start_get_it_created_beside_the_others() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings("{\"hooks\":{\"Stop\":[]}}");
        let command = register_command(&fixture);

        add_register_hook(&fixture.ctx).unwrap();

        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        assert_eq!(
            after,
            json!({"hooks": {"Stop": [], "SessionStart": [register_entry(&command)]}})
        );
    }

    #[test]
    fn settings_of_an_unexpected_shape_are_refused_without_a_change() {
        let cases = [
            ("[]", "settings that are not an object"),
            ("{\"hooks\": []}", "a `hooks` that is not an object"),
            (
                "{\"hooks\": {\"SessionStart\": {}}}",
                "a `SessionStart` that is not an array",
            ),
            (
                "{\"hooks\": {\"SessionStart\": null}}",
                "a `SessionStart` that is not an array",
            ),
        ];
        for (text, found) in cases {
            let fixture = Fixture::bare(unused_port());
            fixture.write_settings(text);
            let past = backdate(&fixture.ctx.settings_path());

            let error = add_register_hook(&fixture.ctx).unwrap_err();

            assert!(
                matches!(error, InstallError::SettingsUnexpectedShape { .. }),
                "{error}"
            );
            assert_eq!(
                error.to_string(),
                format!(
                    "{} has {found}, so it was left as it is",
                    fixture.ctx.settings_path().display()
                )
            );
            assert_eq!(fixture.settings(), text);
            assert_eq!(modified(&fixture.ctx.settings_path()), past);
        }
    }

    #[test]
    fn the_register_hook_step_refuses_invalid_json_and_a_missing_file() {
        let fixture = Fixture::bare(unused_port());
        let error = add_register_hook(&fixture.ctx).unwrap_err();
        assert!(
            matches!(error, InstallError::SettingsMissing { .. }),
            "{error}"
        );

        fixture.write_settings("{\"hooks\": ");
        let error = add_register_hook(&fixture.ctx).unwrap_err();
        assert!(
            matches!(error, InstallError::SettingsInvalid { .. }),
            "{error}"
        );
        assert_eq!(fixture.settings(), "{\"hooks\": ");
    }

    #[test]
    fn the_trailing_newline_of_the_register_hook_rewrite_is_kept_exactly_when_there_was_one() {
        let with = Fixture::bare(unused_port());
        with.write_settings(&settings_text(OLD_COMMAND));
        add_register_hook(&with.ctx).unwrap();
        assert!(with.settings().ends_with("}\n"));

        let without = Fixture::bare(unused_port());
        without.write_settings(settings_text(OLD_COMMAND).trim_end());
        add_register_hook(&without.ctx).unwrap();
        assert!(without.settings().ends_with('}'));
    }

    #[test]
    fn permissions_are_kept_when_the_register_hook_is_added() {
        let fixture = Fixture::prepared(unused_port());
        let path = fixture.ctx.settings_path();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        add_register_hook(&fixture.ctx).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn a_symlinked_settings_file_stays_a_link_when_the_register_hook_is_added() {
        let fixture = Fixture::prepared(unused_port());
        let link = fixture.ctx.settings_path();
        let target = fixture.ctx.home.join("dotfiles-settings.json");
        fs::rename(&link, &target).unwrap();
        symlink(&target, &link).unwrap();

        add_register_hook(&fixture.ctx).unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        let written: Value = serde_json::from_str(&fs::read_to_string(&target).unwrap()).unwrap();
        assert_eq!(
            written.pointer("/hooks/SessionStart/2"),
            Some(&register_entry(&register_command(&fixture)))
        );
    }

    fn instruction_command_of(fixture: &Fixture) -> String {
        format!(
            "{} instruction 2>/dev/null || true",
            fixture.ctx.board_command()
        )
    }

    fn instruction_entry(command: &str) -> Value {
        json!({"hooks": [{"type": "command", "command": command, "timeout": 5}]})
    }

    #[test]
    fn the_instruction_command_has_the_shape_the_hook_command_test_runs() {
        let fixture = Fixture::prepared(unused_port());
        let relative = fixture
            .ctx
            .repo_root
            .strip_prefix(&fixture.ctx.home)
            .unwrap()
            .display();

        assert_eq!(
            instruction_command(&fixture.ctx),
            format!("~/{relative}/bin/session-board instruction 2>/dev/null || true")
        );
    }

    #[test]
    fn the_instruction_hook_is_added_once_and_the_rest_of_the_file_is_unchanged() {
        let fixture = Fixture::prepared(unused_port());
        add_register_hook(&fixture.ctx).unwrap();
        let before: Value = serde_json::from_str(&fixture.settings()).unwrap();
        let command = instruction_command_of(&fixture);
        let path = fixture.ctx.settings_path().display().to_string();

        let actions = add_instruction_hook(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [format!(
                "added the board instruction hook to {path}: {command}"
            )]
        );
        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        let mut expected = before;
        expected["hooks"]["SessionStart"]
            .as_array_mut()
            .unwrap()
            .push(instruction_entry(&command));
        assert_eq!(after, expected);
        assert_eq!(after["hooks"]["SessionStart"].as_array().unwrap().len(), 4);
        assert!(after["hooks"]["SessionStart"][3].get("matcher").is_none());
        let keys = |value: &Value| {
            value
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&after), keys(&expected));
        assert_eq!(keys(&after["hooks"]), keys(&expected["hooks"]));
    }

    #[test]
    fn a_second_run_reports_the_instruction_hook_and_writes_nothing() {
        let fixture = Fixture::prepared(unused_port());
        add_instruction_hook(&fixture.ctx).unwrap();
        let written = fixture.settings();
        let past = backdate(&fixture.ctx.settings_path());
        let command = instruction_command_of(&fixture);
        let path = fixture.ctx.settings_path().display().to_string();

        let actions = add_instruction_hook(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [format!(
                "the board instruction hook in {path} already runs {command}"
            )]
        );
        assert_eq!(fixture.settings(), written);
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn an_instruction_hook_under_a_matcher_counts_as_present() {
        let fixture = Fixture::bare(unused_port());
        let command = instruction_command_of(&fixture);
        let text = settings_text(OLD_COMMAND).replace(&format!("{OLD_COMMAND} relink"), &command);
        fixture.write_settings(&text);
        let past = backdate(&fixture.ctx.settings_path());

        let actions = add_instruction_hook(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [format!(
                "the board instruction hook in {} already runs {command}",
                fixture.ctx.settings_path().display()
            )]
        );
        assert_eq!(fixture.settings(), text);
        assert_eq!(modified(&fixture.ctx.settings_path()), past);
    }

    #[test]
    fn another_board_checkouts_instruction_hook_does_not_count_as_present() {
        let fixture = Fixture::bare(unused_port());
        let other = "~/elsewhere/bin/session-board instruction 2>/dev/null || true";
        fixture.write_settings(
            &settings_text(OLD_COMMAND).replace(&format!("{OLD_COMMAND} relink"), other),
        );

        add_instruction_hook(&fixture.ctx).unwrap();

        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        assert_eq!(after["hooks"]["SessionStart"].as_array().unwrap().len(), 3);
        assert_eq!(
            after["hooks"]["SessionStart"][1]["hooks"][0]["command"],
            other
        );
        assert_eq!(
            after["hooks"]["SessionStart"][2],
            instruction_entry(&instruction_command_of(&fixture))
        );
    }

    #[test]
    fn the_register_hook_does_not_count_as_the_instruction_hook() {
        let fixture = Fixture::prepared(unused_port());
        add_register_hook(&fixture.ctx).unwrap();

        let actions = add_instruction_hook(&fixture.ctx).unwrap();

        assert!(
            matches!(actions[..], [Action::InstructionHookAdded { .. }]),
            "{actions:?}"
        );
    }

    #[test]
    fn settings_without_hooks_get_the_instruction_hook_created() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings("{\"model\":\"opus\"}\n");
        let command = instruction_command_of(&fixture);

        add_instruction_hook(&fixture.ctx).unwrap();

        let after: Value = serde_json::from_str(&fixture.settings()).unwrap();
        assert_eq!(
            after,
            json!({"model": "opus", "hooks": {"SessionStart": [instruction_entry(&command)]}})
        );
    }

    #[test]
    fn the_instruction_hook_step_refuses_what_it_cannot_edit_without_a_change() {
        let fixture = Fixture::bare(unused_port());
        let error = add_instruction_hook(&fixture.ctx).unwrap_err();
        assert!(
            matches!(error, InstallError::SettingsMissing { .. }),
            "{error}"
        );

        let cases = [
            ("{\"hooks\": ", false),
            ("[]", true),
            ("{\"hooks\": {\"SessionStart\": {}}}", true),
        ];
        for (text, is_shape_error) in cases {
            fixture.write_settings(text);
            let past = backdate(&fixture.ctx.settings_path());

            let error = add_instruction_hook(&fixture.ctx).unwrap_err();

            assert_eq!(
                matches!(error, InstallError::SettingsUnexpectedShape { .. }),
                is_shape_error,
                "{error}"
            );
            assert_eq!(fixture.settings(), text);
            assert_eq!(modified(&fixture.ctx.settings_path()), past);
        }
    }

    #[test]
    fn the_trailing_newline_of_the_instruction_hook_rewrite_is_kept_exactly_when_there_was_one() {
        let with = Fixture::bare(unused_port());
        with.write_settings(&settings_text(OLD_COMMAND));
        add_instruction_hook(&with.ctx).unwrap();
        assert!(with.settings().ends_with("}\n"));

        let without = Fixture::bare(unused_port());
        without.write_settings(settings_text(OLD_COMMAND).trim_end());
        add_instruction_hook(&without.ctx).unwrap();
        assert!(without.settings().ends_with('}'));
    }

    #[test]
    fn permissions_are_kept_when_the_instruction_hook_is_added() {
        let fixture = Fixture::prepared(unused_port());
        let path = fixture.ctx.settings_path();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        add_instruction_hook(&fixture.ctx).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn a_symlinked_settings_file_stays_a_link_when_the_instruction_hook_is_added() {
        let fixture = Fixture::prepared(unused_port());
        let link = fixture.ctx.settings_path();
        let target = fixture.ctx.home.join("dotfiles-settings.json");
        fs::rename(&link, &target).unwrap();
        symlink(&target, &link).unwrap();

        add_instruction_hook(&fixture.ctx).unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        let written: Value = serde_json::from_str(&fs::read_to_string(&target).unwrap()).unwrap();
        assert_eq!(
            written.pointer("/hooks/SessionStart/2"),
            Some(&instruction_entry(&instruction_command_of(&fixture)))
        );
    }
}
