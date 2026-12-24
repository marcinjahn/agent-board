//! The pull request a finished `Bash` call opened, or found open already. Of the call's command
//! and output nothing but the address is taken.

use board_core::pull_request::PullRequest;
use serde_json::{Map, Value};

/// The command that opens a pull request, whose calls the hook set always reports.
const CREATE_COMMAND: &str = "gh pr create";

/// The pull request of a call that succeeded. `further_command` is the command the hook entry
/// names, for an entry of a further command.
pub(crate) fn of_a_successful_call(
    fields: &Map<String, Value>,
    further_command: Option<&str>,
) -> Option<PullRequest> {
    if !ran(fields, further_command) {
        return None;
    }
    let response = fields.get("tool_response")?;
    let text = |pointer| response.pointer(pointer).and_then(Value::as_str);
    text("/gitOperation/pr/url")
        .and_then(PullRequest::from_url)
        .or_else(|| text("/stdout").and_then(PullRequest::find_in))
}

/// The pull request a failed call says is open already. `further_command` is as for
/// [`of_a_successful_call`].
pub(crate) fn of_a_failed_call(
    fields: &Map<String, Value>,
    further_command: Option<&str>,
) -> Option<PullRequest> {
    if !ran(fields, further_command) {
        return None;
    }
    let error = fields.get("error")?.as_str()?;
    let (_, refusal) = error.split_once("a pull request for branch")?;
    let (_, existing) = refusal.split_once("already exists")?;
    PullRequest::find_in(existing)
}

/// Whether the call is a `Bash` call that runs the command. The condition of a hook entry lets
/// some calls through that do not, such as one too complex for Claude Code to take apart.
fn ran(fields: &Map<String, Value>, further_command: Option<&str>) -> bool {
    fields.get("tool_name").and_then(Value::as_str) == Some("Bash")
        && fields
            .get("tool_input")
            .and_then(|input| input.get("command"))
            .and_then(Value::as_str)
            .is_some_and(|line| holds(line, further_command.unwrap_or(CREATE_COMMAND)))
}

/// Whether the words of `command` stand in a row in `line`, the first of them as it is or as the
/// file name of a path.
fn holds(line: &str, command: &str) -> bool {
    let mut wanted = words(command);
    let Some(program) = wanted.next() else {
        return false;
    };
    let arguments: Vec<&str> = wanted.collect();
    let line: Vec<&str> = words(line).collect();
    line.iter().enumerate().any(|(at, word)| {
        let is_program = *word == program
            || word
                .rsplit_once('/')
                .is_some_and(|(_, file_name)| file_name == program);
        is_program && line[at + 1..].starts_with(&arguments)
    })
}

/// The words of a shell command line, without telling quoted text from the rest.
fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| {
        c.is_whitespace() || matches!(c, '\'' | '"' | ';' | '&' | '|' | '(' | ')' | '`')
    })
    .filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_held_as_words_in_a_row() {
        for (line, command) in [
            ("gh pr create", "gh pr create"),
            ("gh  pr\tcreate --draft", "gh pr create"),
            ("cd sub && gh pr create --body \"x\"", "gh pr create"),
            ("true;gh pr create|cat", "gh pr create"),
            ("url=$(gh pr create)", "gh pr create"),
            ("echo `gh pr create`", "gh pr create"),
            ("bash -c 'gh pr create'", "gh pr create"),
            ("/usr/bin/gh pr create", "gh pr create"),
            ("create-pr --draft", "create-pr"),
            ("~/scripts/create-pr", "create-pr"),
            ("\"/home/user/my scripts/create-pr\"", "create-pr"),
            ("git push&&hub pull-request -m x", "hub pull-request"),
        ] {
            assert!(holds(line, command), "{command:?} in {line:?}");
        }
    }

    #[test]
    fn a_command_is_not_held_by_other_words() {
        for (line, command) in [
            ("", "gh pr create"),
            ("gh pr", "gh pr create"),
            ("gh pr view 1", "gh pr create"),
            ("gh pr --draft create", "gh pr create"),
            ("gh pr created", "gh pr create"),
            ("sigh pr create", "gh pr create"),
            ("gh/x pr create", "gh pr create"),
            ("create-pr.sh", "create-pr"),
            ("cat create-pr/notes", "create-pr"),
            ("hub /x/pull-request", "hub pull-request"),
            ("create-pr", ""),
            ("create-pr", " ; "),
        ] {
            assert!(!holds(line, command), "{command:?} in {line:?}");
        }
    }
}
