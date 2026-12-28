//! A workspace an agent entered or edited in, known without its path once it was read back.

use serde::{Deserialize, Serialize};

use crate::tool_call::WorkspaceUse;

/// The directory that holds the worktrees of a repository. One of the same name is the same
/// workspace elsewhere.
const WORKTREES: &str = ".worktrees";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UsedWorkspace {
    /// The last part of its path.
    pub name: String,
    is_worktree: bool,
    /// Tells its path from another without holding it.
    path_mark: u64,
    /// Whether it was entered, else it was edited in.
    is_entered: bool,
    #[serde(skip)]
    pub directory: Option<String>,
}

impl UsedWorkspace {
    pub fn new(directory: &str, how: WorkspaceUse) -> Self {
        let directory = directory.trim_end_matches('/');
        let mut parts = directory.rsplit('/');
        Self {
            name: parts.next().unwrap_or_default().to_owned(),
            is_worktree: parts.next() == Some(WORKTREES),
            path_mark: fingerprint(directory),
            is_entered: how == WorkspaceUse::Entered,
            directory: Some(directory.to_owned()),
        }
    }

    /// The same without its path.
    pub fn without_directory(self) -> Self {
        Self {
            directory: None,
            ..self
        }
    }

    pub const fn is_entered(&self) -> bool {
        self.is_entered
    }

    /// Whether this is the workspace a plan recorded.
    pub fn is_recorded_as(&self, recorded: &Self) -> bool {
        self.path_mark == recorded.path_mark
            || (self.name == recorded.name && (self.is_worktree || recorded.is_worktree))
    }

    /// Adds `workspace` to `list`, which holds each path once, in a fixed order.
    pub fn add_to(list: &mut Vec<Self>, workspace: Self) {
        if let Some(known) = list
            .iter_mut()
            .find(|known| known.path_mark == workspace.path_mark)
        {
            known.is_entered |= workspace.is_entered;
            known.directory = known.directory.take().or(workspace.directory);
        } else {
            list.push(workspace);
            list.sort_by(|a, b| (&a.name, a.path_mark).cmp(&(&b.name, b.path_mark)));
        }
    }

    /// Whether both say the same in a line, which leaves the directory out.
    pub fn is_written_as(&self, other: &Self) -> bool {
        self.path_mark == other.path_mark && self.is_entered == other.is_entered
    }
}

/// FNV-1a: marks are written to disk, so they have to stay the same in every build.
pub(super) fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}
