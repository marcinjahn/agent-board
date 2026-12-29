//! What `git` says of a repository and of the working files of its workspaces, read without
//! changing either and without running any program that they name.
//!
//! Whoever works in a workspace can write its files and the repository's configuration, attributes
//! and hooks at any moment, also during a read. So the calls that compare anything never use the
//! repository as their git directory: they use a [`neutral`] one made for the read, which reaches
//! the repository's objects as alternates. An attribute can still name a filter or a diff driver
//! there, but no configuration says which program that is. Nor are they told where the working
//! files are: the server reads those itself, without following a link, and gives `git` a
//! [`snapshot`] of them from memory. The few calls that do look at the repository itself
//! (`rev-parse`, `config`, `remote`, `for-each-ref`) start no program under any configuration.

mod changes;
mod commits;
mod files;
mod git;
mod ignore_rules;
mod index;
mod line_endings;
mod memory;
mod neutral;
mod new_files;
mod snapshot;
mod submodules;
#[cfg(test)]
pub(crate) mod tests;
mod turns;
mod version;
mod working_files;

use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};

pub use self::changes::{Attributes, Change, ChangeKind, Lines};
pub use self::commits::{Commit, CommitReads, ObjectId};
pub use self::files::RepositoryPath;
use self::files::{Tree, content_of_user, open_file, read_up_to};
use self::git::{Call, Git};
use self::ignore_rules::IgnoreList;
use self::memory::MemoryFile;
use self::neutral::{MAX_RULES_BYTES, NeutralDirectory, ObjectFormat};
use self::new_files::IgnoreRules;
pub use self::snapshot::MissingFile;
use self::snapshot::{FileSettings, MAX_INDEX_BYTES, Workspace};
use self::turns::Turns;
pub use self::working_files::{NewFile, WorkspaceReads};

/// The subdirectory of the private directory that holds the neutral directories.
const DIRECTORY: &str = "repository-reads";

/// How many repositories are read at the same time.
const REPOSITORIES_AT_ONCE: usize = 4;

/// How repositories are read.
#[derive(Debug, Clone)]
pub struct ReadSettings {
    /// The `git` to run, looked up on `PATH` unless it is a path (default `git`).
    pub program: OsString,
    /// How long one call may take before the program is killed, and how long a read waits for its
    /// turn (default 10 s).
    pub call_limit: Duration,
    /// How many bytes one call may print (default 16 MiB).
    pub output_limit: u64,
    /// Up to how many bytes a new file is read (default 1 MiB).
    pub file_limit: u64,
    /// Without one, working files cannot be read.
    pub private_directory: Option<PathBuf>,
    pub user_configuration: UserConfiguration,
}

impl Default for ReadSettings {
    fn default() -> Self {
        Self {
            program: "git".into(),
            call_limit: Duration::from_secs(10),
            output_limit: 16 << 20,
            file_limit: 1 << 20,
            private_directory: None,
            user_configuration: UserConfiguration::of_the_environment(),
        }
    }
}

/// Where the user's own list of ignored files is looked up.
#[derive(Debug, Clone, Default)]
pub struct UserConfiguration {
    /// `HOME`.
    pub home: Option<PathBuf>,
    /// `XDG_CONFIG_HOME`.
    pub config_home: Option<PathBuf>,
}

impl UserConfiguration {
    fn of_the_environment() -> Self {
        let directory = |name| {
            env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Self {
            home: directory("HOME"),
            config_home: directory("XDG_CONFIG_HOME"),
        }
    }

    /// Where `git` looks for the list when no setting names one.
    fn default_ignore_list(&self) -> Option<PathBuf> {
        self.config_home
            .clone()
            .or_else(|| Some(self.home.as_ref()?.join(".config")))
            .map(|directory| directory.join("git/ignore"))
    }
}

/// Why something was not read. No reason holds a path or anything that `git` printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReadFailure {
    #[error("git could not be started: {0}")]
    NotStarted(io::ErrorKind),
    #[error("git did not answer in time")]
    TimedOut,
    #[error("git failed: {0}")]
    Failed(ExitStatus),
    #[error("this cannot be read")]
    CannotBeRead,
    /// Working files are compared in a directory of the server's own, which it does not use while
    /// others can open it.
    #[error("the private directory is open to others")]
    PrivateDirectoryOpen,
    #[error("git is too old")]
    GitTooOld,
    #[error("other reads did not end in time")]
    Busy,
}

/// Reads repositories, one read at a time for each.
#[derive(Debug, Clone)]
pub struct RepositoryReads(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    git: Git,
    file_limit: u64,
    private: Option<PrivateDirectory>,
    user_configuration: UserConfiguration,
    turns: Turns,
}

/// A repository that was found.
#[derive(Debug)]
struct Repository {
    root: PathBuf,
    /// The canonical git directory that all its workspaces share.
    common: PathBuf,
    format: ObjectFormat,
}

impl RepositoryReads {
    /// Removes what a server that was killed left of its reads. It blocks.
    #[must_use]
    pub fn open(settings: ReadSettings) -> Self {
        let private = settings
            .private_directory
            .map(|path| PrivateDirectory::new(path).subdirectory(DIRECTORY));
        if let Some(private) = &private {
            neutral::sweep(private);
        }
        Self(Arc::new(Shared {
            git: Git {
                program: settings.program,
                call_limit: settings.call_limit,
                output_limit: settings.output_limit,
            },
            file_limit: settings.file_limit,
            private,
            user_configuration: settings.user_configuration,
            turns: Turns::new(REPOSITORIES_AT_ONCE, settings.call_limit),
        }))
    }

    /// Starts a read of the commits of the repository at `root`. The repository's turn is held
    /// until the value is dropped.
    ///
    /// # Errors
    ///
    /// [`ReadFailure`] when there is no such repository, or it is not its turn in time.
    pub async fn commits(&self, root: &Path) -> Result<CommitReads, ReadFailure> {
        let repository = self.0.repository(root).await?;
        let turn = self.0.turns.take(&repository.common).await?;
        let private = self.0.private.clone();
        let common = repository.common.clone();
        let format = repository.format;
        let neutral = blocking(move || {
            private
                .and_then(|private| NeutralDirectory::in_private(&private, format, &common).ok())
                .map_or_else(
                    // It holds nothing of a working file, so commits need no private directory.
                    || NeutralDirectory::in_directory(&env::temp_dir(), format, &common),
                    Ok,
                )
        })
        .await?;
        Ok(CommitReads::new(
            Arc::clone(&self.0),
            repository,
            neutral,
            turn,
        ))
    }

    /// Starts a read of the working files of `workspace`, a workspace of the repository at `root`
    /// other than its main one, and of the repository's commits. The repository's turn is held
    /// until the value is dropped.
    ///
    /// # Errors
    ///
    /// [`ReadFailure`] when `workspace` is no such workspace, its index cannot be read, or it is
    /// not the repository's turn in time.
    pub async fn workspace(
        &self,
        root: &Path,
        workspace: &Path,
    ) -> Result<WorkspaceReads, ReadFailure> {
        let private = self.0.private.clone().ok_or(ReadFailure::CannotBeRead)?;
        let repository = self.0.repository(root).await?;
        let turn = self.0.turns.take(&repository.common).await?;

        let given = workspace.to_owned();
        let (workspace, tree) = blocking(move || {
            let path = given.canonicalize()?;
            let tree = Tree::open(&path)?;
            Ok((path, tree))
        })
        .await?;
        let found = self.0.look_at_workspace(&workspace).await?;
        let handed = self.0.handed_settings(&workspace).await?;
        let user_list = self.0.user_ignore_list().await?;

        let common = repository.common.clone();
        let format = repository.format;
        let head = found.head.clone();
        let (neutral, workspace) = blocking(move || {
            let is_own_worktree = found.top.canonicalize()? == workspace
                && found.common.canonicalize()? == common
                && found.git_directory.canonicalize()? != common;
            if !is_own_worktree {
                return Err(refused());
            }
            let neutral = NeutralDirectory::in_private(&private, format, &common)?;
            let workspace =
                open_workspace(workspace, common, tree, &found.index, handed, user_list)?;
            Ok((neutral, workspace))
        })
        .await?;

        let commits = CommitReads::new(Arc::clone(&self.0), repository, neutral, turn);
        Ok(WorkspaceReads::new(commits, workspace, head))
    }
}

/// Takes what is read once for the whole read: the index, the settings and the ignore lists that
/// lie in no directory of the workspace. `path` and `common` have to be canonical.
fn open_workspace(
    path: PathBuf,
    common: PathBuf,
    tree: Tree,
    index: &Path,
    handed: HandedSettings,
    user_list: Option<PathBuf>,
) -> io::Result<Workspace> {
    let (Some(directory), Some(name)) = (index.parent(), index.file_name()) else {
        return Err(refused());
    };
    let directory = directory.canonicalize()?;
    if !directory.starts_with(&common) {
        return Err(refused());
    }
    let index = open_file(&directory.join(name))?;
    let index_time = index.metadata()?.modified()?;
    let index = read_up_to(index, MAX_INDEX_BYTES)?.ok_or_else(refused)?;

    let common_tree = Tree::open(&common)?;
    let excluded = common_tree.content("info/exclude", MAX_RULES_BYTES)?;
    // One that lies elsewhere is no file of the repository, so it is not read.
    let own_list = match handed.ignore_list.map(|named| path.join(named)) {
        Some(named) => {
            if let Ok(below) = named.strip_prefix(&path) {
                tree.content(below, MAX_RULES_BYTES)?
            } else if let Ok(below) = named.strip_prefix(&common) {
                common_tree.content(below, MAX_RULES_BYTES)?
            } else {
                None
            }
        }
        None => None,
    };
    let general = match (own_list, user_list) {
        (Some(own_list), _) => Some(own_list),
        (None, Some(user_list)) => content_of_user(&user_list, MAX_RULES_BYTES)?,
        (None, None) => None,
    };
    Ok(Workspace {
        path,
        common,
        tree,
        index: MemoryFile::new(&index)?,
        index_time,
        ignore_rules: IgnoreRules {
            ignore_case: handed.ignores_case,
            general: excluded
                .iter()
                .chain(&general)
                .map(|list| IgnoreList::parse(list, handed.ignores_case))
                .collect(),
        },
        settings: handed.files,
    })
}

/// What a workspace says of itself.
struct FoundWorkspace {
    top: PathBuf,
    common: PathBuf,
    git_directory: PathBuf,
    index: PathBuf,
    head: ObjectId,
}

/// The settings of a repository that decide what its working files are compared as. They are data:
/// none of them names a program.
struct HandedSettings {
    files: FileSettings,
    ignores_case: bool,
    ignore_list: Option<PathBuf>,
}

impl Shared {
    async fn repository(&self, root: &Path) -> Result<Repository, ReadFailure> {
        self.git.require_supported().await?;
        let given = root.to_owned();
        let root = blocking(move || given.canonicalize()).await?;
        let output = self
            .look(Call::new(&root).arguments([
                "rev-parse",
                "--path-format=absolute",
                "--show-prefix",
                "--show-object-format",
                "--git-common-dir",
            ]))
            .await?;
        // A prefix means that the directory lies somewhere in another repository.
        let [b"", format, common] = lines(&output)[..] else {
            return Err(ReadFailure::CannotBeRead);
        };
        let format = ObjectFormat::from_name(format).ok_or(ReadFailure::CannotBeRead)?;
        let common = path(common);
        let common = blocking(move || common.canonicalize()).await?;
        Ok(Repository {
            root,
            common,
            format,
        })
    }

    async fn look_at_workspace(&self, workspace: &Path) -> Result<FoundWorkspace, ReadFailure> {
        let output = self
            .look(Call::new(workspace).arguments([
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-common-dir",
                "--absolute-git-dir",
                "--git-path",
                "index",
                "HEAD^{commit}",
            ]))
            .await?;
        let [top, common, git_directory, index, head] = lines(&output)[..] else {
            return Err(ReadFailure::CannotBeRead);
        };
        Ok(FoundWorkspace {
            top: path(top),
            common: path(common),
            git_directory: path(git_directory),
            index: path(index),
            head: ObjectId::from_bytes(head).ok_or(ReadFailure::CannotBeRead)?,
        })
    }

    async fn handed_settings(&self, workspace: &Path) -> Result<HandedSettings, ReadFailure> {
        const NAMES: &str = "^core\\.(autocrlf|filemode|symlinks|ignorecase|excludesfile)$";
        let mut handed = HandedSettings {
            files: FileSettings {
                normalises_line_endings: false,
                trusts_modes: true,
                has_links: true,
            },
            ignores_case: false,
            ignore_list: None,
        };
        let call = Call::new(workspace).arguments(["config", "-z", "--get-regexp", NAMES]);
        let Some(output) = self.git.read_or_none(call).await? else {
            return Ok(handed);
        };
        for entry in output
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
        {
            let (name, value) = match entry.iter().position(|byte| *byte == b'\n') {
                Some(end) => (&entry[..end], &entry[end + 1..]),
                // A name alone switches the setting on.
                None => (entry, &b"true"[..]),
            };
            match name {
                b"core.autocrlf" => {
                    handed.files.normalises_line_endings =
                        is_on(value) || value.eq_ignore_ascii_case(b"input");
                }
                b"core.filemode" => handed.files.trusts_modes = is_on(value),
                b"core.symlinks" => handed.files.has_links = is_on(value),
                b"core.ignorecase" => handed.ignores_case = is_on(value),
                b"core.excludesfile" => {
                    // A `~` leads to a home directory, where no list of the repository is looked
                    // for.
                    let is_own = !value.is_empty() && !value.starts_with(b"~");
                    handed.ignore_list = is_own.then(|| path(value));
                }
                _ => return Err(ReadFailure::CannotBeRead),
            }
        }
        Ok(handed)
    }

    /// The list of ignored files that the user's own configuration names, else the one at the
    /// default place.
    async fn user_ignore_list(&self) -> Result<Option<PathBuf>, ReadFailure> {
        let call = Call::new(Path::new("/"))
            .with_user_configuration(&self.user_configuration)
            .arguments([
                "config",
                "-z",
                "--includes",
                "--type=path",
                "--get",
                "core.excludesFile",
            ]);
        Ok(match self.git.read_or_none(call).await? {
            Some(output) => Some(path(output.strip_suffix(b"\0").unwrap_or(&output)))
                .filter(|path| path.is_absolute()),
            None => self.user_configuration.default_ignore_list(),
        })
    }

    /// The answer of a call that looks at a directory, which fails for one that is no repository.
    async fn look(&self, call: Call) -> Result<Vec<u8>, ReadFailure> {
        self.git.read(call).await.map_err(|failure| match failure {
            ReadFailure::Failed(_) => ReadFailure::CannotBeRead,
            other => other,
        })
    }
}

/// Runs `work` where it may block. Why it failed is told only as far as it holds no path.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, ReadFailure> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(error)) if error.kind() == io::ErrorKind::TimedOut => Err(ReadFailure::TimedOut),
        Ok(Err(error)) if is_of_open_directory(&error) => Err(ReadFailure::PrivateDirectoryOpen),
        Ok(Err(_)) | Err(_) => Err(ReadFailure::CannotBeRead),
    }
}

fn is_of_open_directory(error: &io::Error) -> bool {
    matches!(
        error.get_ref().and_then(|source| source.downcast_ref()),
        Some(PrivateDirectoryError::OpenToOthers { .. })
    )
}

fn refused() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

/// Whether `git` takes the value of a setting for true.
fn is_on(value: &[u8]) -> bool {
    [&b"true"[..], b"yes", b"on"]
        .iter()
        .any(|on| value.eq_ignore_ascii_case(on))
        || std::str::from_utf8(value)
            .ok()
            .and_then(|value| value.parse::<i64>().ok())
            .is_some_and(|number| number != 0)
}

fn lines(output: &[u8]) -> Vec<&[u8]> {
    output
        .strip_suffix(b"\n")
        .unwrap_or(output)
        .split(|byte| *byte == b'\n')
        .collect()
}

fn path(bytes: &[u8]) -> PathBuf {
    OsStr::from_bytes(bytes).into()
}
