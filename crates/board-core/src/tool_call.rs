//! What a session event tells of a tool call beyond its name and id: the jj workspaces it names,
//! the file it edits, the command it runs and the agent it launches.
//!
//! Each type limits what it holds and is read back leniently: a value of a wrong shape is absent.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use crate::session_event::{Line, one_line, token};

/// The longest path that is kept, in characters. Cut short, it would name something else.
pub const PATH_MAX_CHARS: usize = 1000;

/// The longest [`CommandLine`], in characters.
pub const COMMAND_MAX_CHARS: usize = 500;

/// The most workspaces that are kept of one call.
pub const MAX_WORKSPACES: usize = 8;

/// How a call names a workspace, the weakest way first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceUse {
    Named,
    Edited,
    Entered,
}

impl WorkspaceUse {
    fn from_value(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "named" => Some(Self::Named),
            "edited" => Some(Self::Edited),
            "entered" => Some(Self::Entered),
            _ => None,
        }
    }
}

/// A jj workspace a call names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceMention {
    directory: String,
    how: WorkspaceUse,
}

impl WorkspaceMention {
    /// `None` when `directory` is no usable absolute path.
    #[must_use]
    pub fn new(directory: &str, how: WorkspaceUse) -> Option<Self> {
        Some(Self {
            directory: absolute_path(directory)?,
            how,
        })
    }

    /// One mention of each directory, in its strongest way, the strongest first and at most
    /// [`MAX_WORKSPACES`] of them.
    #[must_use]
    pub fn strongest(mentions: impl IntoIterator<Item = Self>) -> Vec<Self> {
        let mut kept: Vec<Self> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        for mention in mentions {
            if let Some(&place) = places.get(&mention.directory) {
                kept[place].how = kept[place].how.max(mention.how);
            } else {
                places.insert(mention.directory.clone(), kept.len());
                kept.push(mention);
            }
        }
        kept.sort_by_key(|mention| std::cmp::Reverse(mention.how));
        kept.truncate(MAX_WORKSPACES);
        kept
    }

    /// The usable mentions of a list, none when the value is not one.
    pub(crate) fn list_from(value: &Value) -> Vec<Self> {
        let mentions = value.as_array().into_iter().flatten();
        Self::strongest(mentions.filter_map(|mention| {
            Self::new(
                mention.get("directory")?.as_str()?,
                WorkspaceUse::from_value(mention.get("how")?)?,
            )
        }))
    }

    #[must_use]
    pub fn directory(&self) -> &str {
        &self.directory
    }

    #[must_use]
    pub const fn how(&self) -> WorkspaceUse {
        self.how
    }
}

/// The file a call edits or writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EditedFile {
    InWorkspace(WorkspaceFile),
    /// A file of no workspace, which is not named.
    Outside,
}

impl EditedFile {
    /// The file at `path` within the workspace at `directory`, or `None` when either is unusable.
    #[must_use]
    pub fn in_workspace(directory: &str, path: &str) -> Option<Self> {
        let within = !path.starts_with('/') && !path.split('/').any(|part| part == "..");
        Some(Self::InWorkspace(WorkspaceFile {
            directory: absolute_path(directory)?,
            path: usable_path(path).filter(|_| within)?,
        }))
    }

    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        if value.as_str() == Some("outside") {
            return Some(Self::Outside);
        }
        let file = value.get("inWorkspace")?;
        Self::in_workspace(
            file.get("directory")?.as_str()?,
            file.get("path")?.as_str()?,
        )
    }
}

/// A file by its workspace and its path there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFile {
    directory: String,
    path: String,
}

impl WorkspaceFile {
    #[must_use]
    pub fn directory(&self) -> &str {
        &self.directory
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// A command's text as one line of at most [`COMMAND_MAX_CHARS`] characters, never empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandLine {
    text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cut: bool,
}

impl CommandLine {
    /// Makes one line of `command`, as [`Line`] does. `None` when nothing is left.
    #[must_use]
    pub fn new(command: &str) -> Option<Self> {
        let (text, cut) = one_line(command, COMMAND_MAX_CHARS);
        (!text.is_empty()).then_some(Self { text, cut })
    }

    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let line = Self::new(value.get("text")?.as_str()?)?;
        Some(Self {
            cut: line.cut || value.get("cut") == Some(&Value::Bool(true)),
            ..line
        })
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the command goes on after the text.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.cut
    }
}

/// How far a launched agent was when its call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchStatus {
    /// The agent runs in the background.
    AsyncLaunched,
    Completed,
}

impl LaunchStatus {
    /// The status Claude Code calls `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "async_launched" => Some(Self::AsyncLaunched),
            "completed" => Some(Self::Completed),
            _ => None,
        }
    }
}

/// The agent a call launched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchedAgent {
    agent_id: String,
    status: LaunchStatus,
}

impl LaunchedAgent {
    /// `None` when `agent_id` is no usable id.
    #[must_use]
    pub fn new(agent_id: &str, status: LaunchStatus) -> Option<Self> {
        Some(Self {
            agent_id: token(agent_id)?,
            status,
        })
    }

    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        Self::new(
            value.get("agentId")?.as_str()?,
            LaunchStatus::from_name(value.get("status")?.as_str()?)?,
        )
    }

    #[must_use]
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    #[must_use]
    pub const fn status(&self) -> LaunchStatus {
        self.status
    }
}

/// What a call's input tells of the call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallDetails {
    /// What the call is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<Line>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<WorkspaceMention>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<EditedFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandLine>,
}

impl CallDetails {
    pub(crate) fn from_value(value: &Value) -> Self {
        Self {
            description: value
                .get("description")
                .and_then(Value::as_str)
                .and_then(Line::new),
            workspaces: value
                .get("workspaces")
                .map_or_default(WorkspaceMention::list_from),
            file: value.get("file").and_then(EditedFile::from_value),
            command: value.get("command").and_then(CommandLine::from_value),
        }
    }
}

pub(crate) fn absolute_path(path: &str) -> Option<String> {
    usable_path(path).filter(|path| path.starts_with('/'))
}

fn usable_path(path: &str) -> Option<String> {
    let usable = !path.is_empty()
        && path.chars().nth(PATH_MAX_CHARS).is_none()
        && !path.chars().any(char::is_control);
    usable.then(|| path.to_owned())
}
