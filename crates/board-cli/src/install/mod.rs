//! The `install` command's logic: pointing the user's Claude setup at this checkout.
//!
//! Every function takes an [`InstallContext`] instead of reading the process
//! environment, so the whole module can be exercised against temporary directories.

pub mod skill_dir;

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

/// The locations `install` works on.
#[derive(Debug, Clone)]
pub struct InstallContext {
    /// The user's home directory.
    pub home: PathBuf,
    /// The root of this repository's checkout.
    pub repo_root: PathBuf,
}

impl InstallContext {
    /// The directory holding the user's Claude configuration.
    #[must_use]
    pub fn claude_dir(&self) -> PathBuf {
        self.home.join(".claude")
    }

    /// The directory the skill loader scans for skills.
    #[must_use]
    pub fn skills_dir(&self) -> PathBuf {
        self.claude_dir().join("skills")
    }

    /// The `board` skill directory.
    #[must_use]
    pub fn skill_dir(&self) -> PathBuf {
        self.skills_dir().join("board")
    }
}

/// One thing `install` did, or found already done. Displays as one report line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The skill directory already links to the checkout.
    SkillDirAlreadyLinked {
        skill_dir: PathBuf,
        repo_root: PathBuf,
    },
    /// The old skill directory was moved to a backup.
    SkillDirMoved { skill_dir: PathBuf, backup: PathBuf },
    /// The skill directory now links to the checkout.
    SkillDirLinked {
        skill_dir: PathBuf,
        repo_root: PathBuf,
    },
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SkillDirAlreadyLinked {
                skill_dir,
                repo_root,
            } => write!(
                f,
                "skill directory {} already links to {}",
                skill_dir.display(),
                repo_root.display()
            ),
            Self::SkillDirMoved { skill_dir, backup } => {
                write!(f, "moved {} to {}", skill_dir.display(), backup.display())
            }
            Self::SkillDirLinked {
                skill_dir,
                repo_root,
            } => {
                write!(
                    f,
                    "linked {} to {}",
                    skill_dir.display(),
                    repo_root.display()
                )
            }
        }
    }
}

/// Why `install` stopped. Whenever one of these is returned for the skill
/// directory, nothing was changed unless the message says otherwise.
#[derive(Debug, Error)]
pub enum InstallError {
    #[error("failed to {operation} {}: {source}", path.display())]
    Io {
        operation: &'static str,
        path: PathBuf,
        source: io::Error,
    },

    #[error("the embedded bootstrap manifest is invalid: {0}")]
    Manifest(#[from] skill_dir::ManifestError),

    #[error(
        "skill directory {} is a symlink to {}, not to {}, so it was left as it is",
        path.display(), target.display(), repo_root.display()
    )]
    ForeignSymlink {
        path: PathBuf,
        target: PathBuf,
        repo_root: PathBuf,
    },

    #[error("skill directory {} is not a directory, so it was left as it is", path.display())]
    NotADirectory { path: PathBuf },

    #[error(
        "{differences}\n{} differs from the board's bootstrap commit, so it was left as it is. \
         Move those edits into the repository at {} or undo them, then run install again.",
        path.display(), repo_root.display()
    )]
    Drift {
        path: PathBuf,
        repo_root: PathBuf,
        differences: skill_dir::Differences,
    },

    #[error("backup {} already exists, so nothing was changed", path.display())]
    BackupExists { path: PathBuf },
}

impl InstallError {
    pub(crate) fn io(operation: &'static str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::Io {
            operation,
            path,
            source,
        }
    }
}
