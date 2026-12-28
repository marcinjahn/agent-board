//! The jj workspaces a tool call names, the file of one it edits, and whether it entered one.
//!
//! A workspace is told by the form of its path alone: no link is followed and the file system is
//! not asked. `home` is always the real path of the user's home directory.

use board_core::tool_call::{EditedFile, PATH_MAX_CHARS, WorkspaceMention, WorkspaceUse};
use serde_json::Value;

use crate::shell_words::{is_program, words};

const WORKSPACES: &str = ".jj-workspaces";
const WORKTREES: &str = ".worktrees";
/// The script that makes and enters workspaces.
const SCRIPT: &str = "workspace.sh";
/// How long the change id is that begins what entering a workspace prints.
const CHANGE_ID_CHARS: usize = 32;

/// The workspaces a call of `tool` with `input` names, from its paths and those in its command.
pub(crate) fn workspaces(tool: &str, input: &Value, home: Option<&str>) -> Vec<WorkspaceMention> {
    let mention = |path: &str, how| WorkspaceMention::new(workspace_of(path, home)?, how);
    let edited = edited_path(tool, input);
    let fields = ["file_path", "notebook_path", "path"].into_iter();
    let in_fields = fields
        .filter_map(|field| input.get(field)?.as_str())
        .filter_map(|path| mention(path, WorkspaceUse::Named));
    let command = command_of(tool, input).unwrap_or_default();
    let in_command = paths_in(command)
        .filter_map(|path| mention(path, WorkspaceUse::Named))
        .filter(|mention| is_literal(mention.directory()));
    let entered = entered_paths(command)
        .into_iter()
        .filter_map(|path| mention(path?, WorkspaceUse::Entered))
        .filter(|mention| is_literal(mention.directory()));
    WorkspaceMention::strongest(
        edited
            .and_then(|path| mention(path, WorkspaceUse::Edited))
            .into_iter()
            .chain(in_fields)
            .chain(in_command)
            .chain(entered),
    )
}

/// The file a call edits or writes. `None` for any other call, and for a path that is unusable.
pub(crate) fn edited_file(tool: &str, input: &Value, home: Option<&str>) -> Option<EditedFile> {
    let path = edited_path(tool, input).filter(|path| is_usable(path))?;
    let Some(directory) = workspace_of(path, home) else {
        return Some(EditedFile::Outside);
    };
    match path[directory.len()..].trim_start_matches('/') {
        "" => Some(EditedFile::Outside),
        within => EditedFile::in_workspace(directory, within),
    }
}

/// Whether a finished call of `tool` entered a workspace, as the script's output says.
pub(crate) fn has_entered(tool: &str, input: &Value, response: &Value) -> bool {
    command_of(tool, input).is_some_and(|command| !entered_paths(command).is_empty())
        && response
            .get("stdout")
            .and_then(Value::as_str)
            .is_some_and(|output| output.lines().any(names_a_change))
}

/// Whether a line begins as the script begins the one it prints of the workspace's change.
fn names_a_change(line: &str) -> bool {
    line.split_once(" |").is_some_and(|(id, _)| {
        id.len() == CHANGE_ID_CHARS && id.bytes().all(|byte| matches!(byte, b'k'..=b'z'))
    })
}

fn command_of<'a>(tool: &str, input: &'a Value) -> Option<&'a str> {
    input.get("command")?.as_str().filter(|_| tool == "Bash")
}

fn edited_path<'a>(tool: &str, input: &'a Value) -> Option<&'a str> {
    let field = match tool {
        "Edit" | "Write" => "file_path",
        "NotebookEdit" => "notebook_path",
        _ => return None,
    };
    input.get(field)?.as_str()
}

/// The absolute paths in the text of a command.
fn paths_in(command: &str) -> impl Iterator<Item = &str> {
    words(command)
        .flat_map(|word| word.split(['=', ',', ':', '<', '>', '{', '}', '\\']))
        .filter(|word| word.starts_with('/'))
}

/// For each time a command has the script enter a workspace, the path of it, or `None` when the
/// command does not say it. `$PWD` is where the last `cd` before it went.
fn entered_paths(command: &str) -> Vec<Option<&str>> {
    let words: Vec<&str> = words(command).collect();
    let mut current = None;
    let mut entered = Vec::new();
    for (at, word) in words.iter().enumerate() {
        let after = |count: usize| words.get(at + count).copied();
        let path_after = |count| after(count).filter(|path| path.starts_with('/'));
        if *word == "cd" {
            current = path_after(1);
        } else if is_program(word, SCRIPT) && after(1) == Some("enter") {
            entered.push(match after(2) {
                Some("$PWD" | "${PWD}") => current,
                _ => path_after(2),
            });
        }
    }
    entered
}

/// Whether a path of a command has nothing in it the shell would put something else for.
fn is_literal(path: &str) -> bool {
    !path.contains(['$', '*', '?', '[', ']'])
}

fn is_usable(path: &str) -> bool {
    path.starts_with('/') && path.chars().nth(PATH_MAX_CHARS).is_none()
}

/// The directory of the workspace `path` is or lies in, as written there. One that goes up again
/// (`..`) may lead out of it.
fn workspace_of<'a>(path: &'a str, home: Option<&str>) -> Option<&'a str> {
    if !is_usable(path) || path.split('/').any(|part| part == "..") {
        return None;
    }
    let grouped = home
        .and_then(|home| path.strip_prefix(home.trim_end_matches('/')))
        .and_then(|rest| rest.strip_prefix("/code/.jj-workspaces/"));
    if let Some(rest) = grouped {
        // `<group>/<repository>/<name>`, which is never read as `<repository>/<name>`.
        return through_parts(path, path.len() - rest.len(), 3);
    }
    after_part(path, WORKSPACES)
        .and_then(|start| through_parts(path, start, 2))
        .or_else(|| {
            let start = after_part(path, WORKTREES)?;
            let repository = path[..start]
                .trim_end_matches('/')
                .strip_suffix(WORKTREES)?;
            (!repository.trim_matches('/').is_empty())
                .then(|| through_parts(path, start, 1))
                .flatten()
        })
}

/// Where the parts of `path` after the first one called `name` begin.
fn after_part(path: &str, name: &str) -> Option<usize> {
    let mut start = 0;
    for part in path.split('/') {
        let next = start + part.len() + 1;
        if part == name && next <= path.len() {
            return Some(next);
        }
        start = next;
    }
    None
}

/// `path` up to the end of the `count` parts that begin at `start`, all of which have a name.
fn through_parts(path: &str, start: usize, count: usize) -> Option<&str> {
    let mut end = start;
    for index in 0..count {
        if index > 0 {
            end += 1;
        }
        let part = path.get(end..)?.split('/').next()?;
        if part.is_empty() || part == "." {
            return None;
        }
        end += part.len();
    }
    Some(&path[..end])
}
