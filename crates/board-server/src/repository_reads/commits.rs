//! Reads of what is committed.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::sync::Arc;

use super::changes::{Attributes, Change, changes, fields, values};
use super::files::RepositoryPath;
use super::git::{Call, Git};
use super::neutral::NeutralDirectory;
use super::turns::Turn;
use super::{ReadFailure, Repository, Shared, lines};

/// The flags of every comparison. A submodule is compared by its commit alone: to ask whether it
/// is dirty, `git` would run inside it.
const COMPARE: [&str; 6] = [
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--find-renames",
    "--submodule=short",
    "--ignore-submodules=dirty",
];
const AS_LIST: [&str; 4] = ["--raw", "--numstat", "--no-abbrev", "-z"];
const AS_PATCH: [&str; 2] = ["--patch", "--full-index"];
/// The flags of `show` that leave only the comparison with the first parent.
const COMMIT_ALONE: [&str; 4] = [
    "--format=",
    "--no-notes",
    "--no-show-signature",
    "--diff-merges=first-parent",
];

/// How many bytes of paths one call is given, well below what the system allows.
const MAX_PATH_BYTES: usize = 100_000;

/// The full id of an object: 40 or 64 lower-case hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(String);

impl ObjectId {
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        let is_id = matches!(id.len(), 40 | 64)
            && id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        is_id.then(|| Self(id.to_owned()))
    }

    pub(super) fn from_bytes(id: &[u8]) -> Option<Self> {
        Self::new(std::str::from_utf8(id).ok()?)
    }

    /// The number that the digits stand for.
    pub(super) fn to_bytes(&self) -> Vec<u8> {
        let digit = |digit: u8| match digit {
            b'a'..=b'f' => digit - b'a' + 10,
            _ => digit - b'0',
        };
        let (pairs, _) = self.0.as_bytes().as_chunks::<2>();
        pairs
            .iter()
            .map(|[high, low]| digit(*high) << 4 | digit(*low))
            .collect()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it stands for no object.
    pub(super) fn is_null(&self) -> bool {
        self.0.bytes().all(|byte| byte == b'0')
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: ObjectId,
    pub parents: Vec<ObjectId>,
    /// The first line of its message.
    pub subject: String,
}

/// A read of the commits of a repository, which holds the repository's turn. Its working files
/// cannot be asked for.
#[derive(Debug)]
pub struct CommitReads {
    shared: Arc<Shared>,
    repository: Repository,
    // Dropped before the turn is given back.
    neutral: NeutralDirectory,
    _turn: Turn,
}

impl CommitReads {
    pub(super) const fn new(
        shared: Arc<Shared>,
        repository: Repository,
        neutral: NeutralDirectory,
        turn: Turn,
    ) -> Self {
        Self {
            shared,
            repository,
            neutral,
            _turn: turn,
        }
    }

    pub(super) fn git(&self) -> &Git {
        &self.shared.git
    }

    pub(super) fn shared(&self) -> &Shared {
        &self.shared
    }

    pub(super) const fn neutral(&self) -> &NeutralDirectory {
        &self.neutral
    }

    /// A call that has the neutral directory as its git directory, and no working files.
    pub(super) fn call(&self) -> Call {
        self.call_without_repository_objects().variable(
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            quoted(&self.repository.common.join("objects")),
        )
    }

    /// The call for a command that writes objects. `git` renews the time of a file that already
    /// holds an object it is asked to write, so it must not find the repository's.
    pub(super) fn call_without_repository_objects(&self) -> Call {
        Call::new(self.neutral.path())
            .variable("GIT_DIR", self.neutral.path())
            .setting("core.attributesFile=/dev/null")
            .setting("core.excludesFile=/dev/null")
    }

    /// A call that takes the attributes of files from `commit`.
    fn call_with_attributes_of(&self, commit: &ObjectId) -> Call {
        self.call().option(format!("--attr-source={commit}"))
    }

    /// The files that differ between two commits.
    pub async fn changes(
        &self,
        from: &ObjectId,
        to: &ObjectId,
    ) -> Result<Vec<Change>, ReadFailure> {
        let call = self
            .call_with_attributes_of(to)
            .arguments(["diff"])
            .arguments(COMPARE)
            .arguments(AS_LIST)
            .arguments([from.as_str(), to.as_str(), "--"]);
        changes(&self.git().read(call).await?).ok_or(ReadFailure::CannotBeRead)
    }

    /// The patch of one file between two commits, with its name before a rename.
    pub async fn patch(
        &self,
        from: &ObjectId,
        to: &ObjectId,
        path: &RepositoryPath,
        old_path: Option<&RepositoryPath>,
    ) -> Result<Vec<u8>, ReadFailure> {
        let call = self
            .call_with_attributes_of(to)
            .arguments(["diff"])
            .arguments(COMPARE)
            .arguments(AS_PATCH)
            .arguments([from.as_str(), to.as_str(), "--"])
            .arguments(names(path, old_path));
        self.git().read(call).await
    }

    /// The files that `commit` changed, against its first parent.
    pub async fn changes_of(&self, commit: &ObjectId) -> Result<Vec<Change>, ReadFailure> {
        let call = self
            .call_with_attributes_of(commit)
            .arguments(["show"])
            .arguments(COMMIT_ALONE)
            .arguments(COMPARE)
            .arguments(AS_LIST)
            .arguments([commit.as_str(), "--"]);
        changes(&self.git().read(call).await?).ok_or(ReadFailure::CannotBeRead)
    }

    /// The patch of one file that `commit` changed, against its first parent.
    pub async fn patch_of(
        &self,
        commit: &ObjectId,
        path: &RepositoryPath,
        old_path: Option<&RepositoryPath>,
    ) -> Result<Vec<u8>, ReadFailure> {
        let call = self
            .call_with_attributes_of(commit)
            .arguments(["show"])
            .arguments(COMMIT_ALONE)
            .arguments(COMPARE)
            .arguments(AS_PATCH)
            .arguments([commit.as_str(), "--"])
            .arguments(names(path, old_path));
        self.git().read(call).await
    }

    pub async fn commit(&self, id: &ObjectId) -> Result<Commit, ReadFailure> {
        let mut commits = self.log(&[id.as_str().to_owned()], 1).await?;
        commits.pop().ok_or(ReadFailure::CannotBeRead)
    }

    /// The commits that `to` has and `from` has not, the newest first and at most `most`.
    pub async fn commits(
        &self,
        from: &ObjectId,
        to: &ObjectId,
        most: usize,
    ) -> Result<Vec<Commit>, ReadFailure> {
        self.log(&[to.as_str().to_owned(), format!("^{from}")], most)
            .await
    }

    async fn log(&self, revisions: &[String], most: usize) -> Result<Vec<Commit>, ReadFailure> {
        let call = self
            .call()
            .arguments([
                "log",
                "-z",
                "--no-patch",
                "--no-notes",
                "--no-show-signature",
                "--no-decorate",
                "--format=%H%x1f%P%x1f%B",
            ])
            .arguments([format!("--max-count={most}")])
            .arguments(revisions)
            .arguments(["--"]);
        let output = self.git().read(call).await?;
        fields(&output)
            .and_then(|commits| commits.into_iter().map(commit).collect())
            .ok_or(ReadFailure::CannotBeRead)
    }

    /// Whether `ancestor` is `descendant` or a commit before it.
    pub async fn is_ancestor(
        &self,
        ancestor: &ObjectId,
        descendant: &ObjectId,
    ) -> Result<bool, ReadFailure> {
        let call = self.call().arguments([
            "merge-base",
            "--is-ancestor",
            ancestor.as_str(),
            descendant.as_str(),
        ]);
        Ok(self.git().read_or_none(call).await?.is_some())
    }

    /// The best common ancestor of two commits; `None` when they have none.
    pub async fn merge_base(
        &self,
        one: &ObjectId,
        other: &ObjectId,
    ) -> Result<Option<ObjectId>, ReadFailure> {
        let call = self
            .call()
            .arguments(["merge-base", one.as_str(), other.as_str()]);
        let Some(output) = self.git().read_or_none(call).await? else {
            return Ok(None);
        };
        only_id(&output).map(Some)
    }

    /// The commit that the `HEAD` of the remote names: that of `origin`, else of the only remote.
    /// `None` when there is no such remote, or its `HEAD` is not known here.
    pub async fn remote_head(&self) -> Result<Option<ObjectId>, ReadFailure> {
        let root = &self.repository.root;
        let output = self
            .git()
            .read(Call::new(root).arguments(["remote"]))
            .await?;
        let remotes = lines(&output);
        let remote = match &remotes[..] {
            remotes if remotes.contains(&&b"origin"[..]) => &b"origin"[..],
            [only] if !only.is_empty() => only,
            _ => return Ok(None),
        };
        let head = [b"refs/remotes/", remote, b"/HEAD"].concat();
        let call = Call::new(root)
            .arguments(["for-each-ref", "--count=1", "--format=%(objectname)"])
            .arguments([OsStr::from_bytes(&head)]);
        let output = self.git().read(call).await?;
        if output.is_empty() {
            return Ok(None);
        }
        only_id(&output).map(Some)
    }

    /// The sizes of the contents of files, in their order.
    pub async fn sizes(&self, contents: &[ObjectId]) -> Result<Vec<u64>, ReadFailure> {
        if contents.is_empty() {
            return Ok(Vec::new());
        }
        let asked = contents
            .iter()
            .flat_map(|id| [id.as_str(), "\n"])
            .flat_map(str::bytes)
            .collect();
        let call = self
            .call()
            .arguments(["cat-file", "--batch-check=%(objectsize)"])
            .input(asked);
        let output = self.git().read(call).await?;
        let sizes: Option<Vec<u64>> = std::str::from_utf8(&output)
            .ok()
            .and_then(|sizes| sizes.lines().map(|size| size.parse().ok()).collect());
        sizes
            .filter(|sizes| sizes.len() == contents.len())
            .ok_or(ReadFailure::CannotBeRead)
    }

    /// The content of a file.
    pub async fn content(&self, content: &ObjectId) -> Result<Vec<u8>, ReadFailure> {
        let call = self
            .call()
            .arguments(["cat-file", "blob", content.as_str()]);
        self.git().read(call).await
    }

    /// The names of what is at the root of `commit`.
    pub async fn root_names(&self, commit: &ObjectId) -> Result<Vec<RepositoryPath>, ReadFailure> {
        let call = self
            .call()
            .arguments(["ls-tree", "-z", "--name-only", commit.as_str(), "--"]);
        let output = self.git().read(call).await?;
        fields(&output)
            .and_then(|names| names.into_iter().map(RepositoryPath::new).collect())
            .ok_or(ReadFailure::CannotBeRead)
    }

    /// The attributes that `commit` gives to `paths`, in their order.
    pub async fn attributes(
        &self,
        commit: &ObjectId,
        paths: &[RepositoryPath],
    ) -> Result<Vec<Attributes>, ReadFailure> {
        read_attributes(self.git(), paths, || self.call_with_attributes_of(commit)).await
    }
}

/// The attributes of `paths`, asked for with as many of the calls of `call` as they need.
pub(super) async fn read_attributes(
    git: &Git,
    paths: &[RepositoryPath],
    call: impl Fn() -> Call,
) -> Result<Vec<Attributes>, ReadFailure> {
    let values = attribute_values(git, paths, ["filter", "linguist-generated"], call).await?;
    Ok(paths
        .iter()
        .zip(values)
        .map(|(path, [filter, generated])| Attributes::new(path.clone(), &filter, &generated))
        .collect())
}

/// The values of the attributes `names` for each of `paths`, in their order.
pub(super) async fn attribute_values<const N: usize>(
    git: &Git,
    paths: &[RepositoryPath],
    names: [&str; N],
    call: impl Fn() -> Call,
) -> Result<Vec<[Vec<u8>; N]>, ReadFailure> {
    let mut found = Vec::with_capacity(paths.len());
    let mut left = paths;
    while !left.is_empty() {
        let mut bytes = 0;
        let fitting = left
            .iter()
            .take_while(|path| {
                bytes += path.as_bytes().len() + 1;
                bytes <= MAX_PATH_BYTES
            })
            .count();
        let (now, later) = left.split_at(fitting.max(1));
        let call = call()
            .arguments(["check-attr", "-z"])
            .arguments(names)
            .arguments(["--"])
            .arguments(now.iter().map(RepositoryPath::as_os_str));
        let output = git.read(call).await?;
        found.extend(values(&output, now, names).ok_or(ReadFailure::CannotBeRead)?);
        left = later;
    }
    Ok(found)
}

/// The arguments that list the files of the index, or a file's patch, against a commit.
pub(super) fn comparison_with(commit: &ObjectId, as_list: bool) -> Vec<&str> {
    let form = if as_list { &AS_LIST[..] } else { &AS_PATCH[..] };
    [
        &["diff", "--cached"][..],
        &COMPARE,
        form,
        &[commit.as_str(), "--"],
    ]
    .concat()
}

/// The names that a file has in a comparison.
pub(super) fn names<'a>(
    path: &'a RepositoryPath,
    old_path: Option<&'a RepositoryPath>,
) -> impl Iterator<Item = &'a OsStr> {
    old_path
        .into_iter()
        .chain([path])
        .map(RepositoryPath::as_os_str)
}

/// A path as the variable of the alternates takes it, in which a `:` would end it.
fn quoted(path: &Path) -> OsString {
    let mut quoted = vec![b'"'];
    for byte in path.as_os_str().as_bytes() {
        if matches!(byte, b'"' | b'\\') {
            quoted.push(b'\\');
        }
        quoted.push(*byte);
    }
    quoted.push(b'"');
    OsString::from_vec(quoted)
}

fn only_id(output: &[u8]) -> Result<ObjectId, ReadFailure> {
    lines(output)
        .first()
        .and_then(|id| ObjectId::from_bytes(id))
        .ok_or(ReadFailure::CannotBeRead)
}

fn commit(entry: &[u8]) -> Option<Commit> {
    let mut parts = entry.splitn(3, |byte| *byte == 0x1f);
    let (id, parents, message) = (parts.next()?, parts.next()?, parts.next()?);
    let subject = message
        .split(|byte| *byte == b'\n')
        .map(<[u8]>::trim_ascii)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    Some(Commit {
        id: ObjectId::from_bytes(id)?,
        parents: parents
            .split(|byte| *byte == b' ')
            .filter(|parent| !parent.is_empty())
            .map(ObjectId::from_bytes)
            .collect::<Option<_>>()?,
        subject: String::from_utf8_lossy(subject).into_owned(),
    })
}
