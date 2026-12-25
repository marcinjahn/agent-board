//! The further commands that create a pull request, which the user names so that a launched
//! session reports their calls too.

use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use board_core::settings::{Setting, Settings};

use crate::env_file::EnvFile;

/// The name of the setting that names the further commands.
pub const SETTING_VARIABLE: &str = "AGENT_BOARD_PR_COMMANDS";

/// One further command, as a pattern of [`SETTING_VARIABLE`] names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrCommand {
    pattern: String,
    command: String,
}

impl PrCommand {
    /// The pattern as a whole: the permission rule a call has to match.
    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// The command the pattern names, without a leading `*/`.
    #[must_use]
    pub fn command(&self) -> &str {
        &self.command
    }
}

impl FromStr for PrCommand {
    type Err = MalformedPrCommands;

    fn from_str(pattern: &str) -> Result<Self, Self::Err> {
        let written = pattern
            .strip_prefix("Bash(")
            .and_then(|rest| rest.strip_suffix(" *)"))
            .ok_or(MalformedPrCommands)?;
        let command = written.strip_prefix("*/").unwrap_or(written);
        let refused = |char: char| matches!(char, '(' | ')' | ',' | '*') || char.is_control();
        if command.is_empty() || command.trim() != command || command.contains(refused) {
            return Err(MalformedPrCommands);
        }
        Ok(Self {
            pattern: pattern.to_owned(),
            command: command.to_owned(),
        })
    }
}

/// The further commands of the setting, each once, in the order they are written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrCommands(Vec<PrCommand>);

impl PrCommands {
    pub fn iter(&self) -> impl Iterator<Item = &PrCommand> {
        self.0.iter()
    }
}

/// A value of [`SETTING_VARIABLE`] with a pattern of another form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a list of patterns Bash(<command> *) separated by commas")]
pub struct MalformedPrCommands;

impl FromStr for PrCommands {
    type Err = MalformedPrCommands;

    /// An empty value names no command.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.trim().is_empty() {
            return Ok(Self::default());
        }
        let mut commands: Vec<PrCommand> = Vec::new();
        for pattern in value.split(',') {
            let command = pattern.trim().parse()?;
            if !commands.contains(&command) {
                commands.push(command);
            }
        }
        Ok(Self(commands))
    }
}

/// Why the environment file's further commands cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum PrCommandsError {
    #[error("cannot read {}: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{variable} is {reason}")]
    Malformed {
        /// The name the setting has in the file.
        variable: String,
        reason: MalformedPrCommands,
    },
}

/// The further commands [`SETTING_VARIABLE`] names in the board's environment file `env_file`.
/// None when the file or the setting is not there.
///
/// # Errors
///
/// Fails when the file cannot be read or a pattern has another form.
pub fn read_setting(env_file: &Path) -> Result<PrCommands, PrCommandsError> {
    let file = EnvFile::read(env_file).map_err(|source| PrCommandsError::Unreadable {
        path: env_file.to_path_buf(),
        source,
    })?;
    Settings::new(|name: &str| file.value(name))
        .get(SETTING_VARIABLE)
        .map_or(Ok(PrCommands::default()), |Setting { variable, value }| {
            value
                .parse()
                .map_err(|reason| PrCommandsError::Malformed { variable, reason })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(value: &str) -> Vec<(String, String)> {
        let commands: PrCommands = value.parse().unwrap();
        commands
            .iter()
            .map(|command| (command.pattern().to_owned(), command.command().to_owned()))
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|&(pattern, command)| (pattern.to_owned(), command.to_owned()))
            .collect()
    }

    #[test]
    fn a_value_names_its_commands_in_order_and_each_once() {
        for (value, expected) in [
            ("", &[][..]),
            ("   ", &[]),
            ("Bash(create-pr *)", &[("Bash(create-pr *)", "create-pr")]),
            (
                " Bash(create-pr *) ,Bash(*/create-pr *)",
                &[
                    ("Bash(create-pr *)", "create-pr"),
                    ("Bash(*/create-pr *)", "create-pr"),
                ],
            ),
            (
                "Bash(hub pull-request *),Bash(create-pr *), Bash(hub pull-request *)",
                &[
                    ("Bash(hub pull-request *)", "hub pull-request"),
                    ("Bash(create-pr *)", "create-pr"),
                ],
            ),
            (
                "Bash(/opt/my scripts/it's *)",
                &[("Bash(/opt/my scripts/it's *)", "/opt/my scripts/it's")],
            ),
        ] {
            assert_eq!(parsed(value), pairs(expected), "{value:?}");
        }
    }

    #[test]
    fn a_value_with_a_pattern_of_another_form_names_no_command() {
        for value in [
            "create-pr",
            "Bash(create-pr)",
            "Bash(create-pr:*)",
            "Read(create-pr *)",
            "bash(create-pr *)",
            "Bash( *)",
            "Bash(*/ *)",
            "Bash(  create-pr *)",
            "Bash(create-pr  *)",
            "Bash(* *)",
            "Bash(create-* *)",
            "Bash(**/create-pr *)",
            "Bash(*/*/create-pr *)",
            "Bash(create-pr * *)",
            "Bash(a(b) *)",
            "Bash(a) *)",
            "Bash(a,b *)",
            "Bash(a\tb *)",
            "Bash(a\u{7} *)",
            "Bash(create-pr *),",
            "Bash(create-pr *),,Bash(hub *)",
            "Bash(create-pr *) Bash(hub *)",
            "Bash(create-pr *),hub",
        ] {
            assert_eq!(
                value.parse::<PrCommands>(),
                Err(MalformedPrCommands),
                "{value:?}"
            );
        }
    }

    fn setting_of(text: &str) -> Result<PrCommands, PrCommandsError> {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("agent-board.env");
        std::fs::write(&path, text).unwrap();
        read_setting(&path)
    }

    #[test]
    fn the_setting_is_read_from_the_environment_file() {
        let expected: PrCommands = "Bash(create-pr *)".parse().unwrap();
        for text in [
            "AGENT_BOARD_PR_COMMANDS=Bash(create-pr *)\n",
            "AGENT_BOARD_PR_COMMANDS=\"Bash(create-pr *)\"\n",
            "SESSION_BOARD_PR_COMMANDS=Bash(create-pr *)\n",
            "AGENT_BOARD_PR_COMMANDS=Bash(create-pr *)\nSESSION_BOARD_PR_COMMANDS=Bash(old *)\n",
        ] {
            assert_eq!(setting_of(text).unwrap(), expected, "{text:?}");
        }
        for text in ["AGENT_BOARD_PR_COMMANDS=\n", "AGENT_BOARD_PORT=1\n"] {
            assert_eq!(setting_of(text).unwrap(), PrCommands::default(), "{text:?}");
        }
    }

    #[test]
    fn a_malformed_setting_is_named_as_the_file_names_it() {
        for variable in ["AGENT_BOARD_PR_COMMANDS", "SESSION_BOARD_PR_COMMANDS"] {
            let error = setting_of(&format!("{variable}=create-pr\n")).unwrap_err();

            assert_eq!(
                error.to_string(),
                format!(
                    "{variable} is not a list of patterns Bash(<command> *) separated by commas"
                )
            );
        }
    }

    #[test]
    fn a_missing_environment_file_names_no_command() {
        let scratch = tempfile::tempdir().unwrap();

        let commands = read_setting(&scratch.path().join("agent-board.env"));

        assert_eq!(commands.unwrap(), PrCommands::default());
    }

    #[test]
    fn an_unreadable_environment_file_is_an_error() {
        let scratch = tempfile::tempdir().unwrap();

        // A directory cannot be read as a file, whoever runs the test.
        let error = read_setting(scratch.path()).unwrap_err();

        assert!(
            matches!(&error, PrCommandsError::Unreadable { path, .. } if path == scratch.path()),
            "{error}"
        );
    }
}
