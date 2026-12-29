//! The files of a workspace as they were at one moment, in a form that `git` can compare.
//!
//! `git` is never told where the workspace is. The server reads its files itself, which follows no
//! link, and hands their content over from memory: `git` then compares a commit with an index made
//! for the read. So nothing that takes a file's place meanwhile is opened, and no attribute has a
//! working file that a filter could be run on.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use super::changes::{Change, ChangeKind};
use super::commits::{CommitReads, ObjectId, attribute_values};
use super::files::{Found, RepositoryPath, Tree, is_absent, read_up_to};
use super::git::Call;
use super::index::{IndexEntry, add_line, entries};
use super::line_endings::{LineEndings, has_crlf, is_text, normalised};
use super::memory::{MemoryFile, pack, path_of};
use super::neutral::MAX_RULES_BYTES;
use super::new_files::{Bounds, IgnoreRules, Tracked, directories_of, new_files};
use super::{ReadFailure, blocking, lines, submodules};

const FILE: u32 = 0o100_644;
const EXECUTABLE: u32 = 0o100_755;
const LINK: u32 = 0o120_000;
const SUBMODULE: u32 = 0o160_000;

/// How large an index can be, and what `git` prints of it.
pub(super) const MAX_INDEX_BYTES: u64 = 256 << 20;

/// How many files are held open, and about how many bytes of them, for one call.
const FILES_AT_ONCE: usize = 100;
const BYTES_AT_ONCE: usize = 32 << 20;

/// How many bytes of changed files are held for a read. What is beyond them is told as changed,
/// but not shown.
const MAX_CHANGED_BYTES: usize = 64 << 20;

const ATTRIBUTES: &[u8] = b".gitattributes";

/// A workspace, with what its repository says of how its files are compared.
#[derive(Debug)]
pub(super) struct Workspace {
    /// Canonical, as `common` is.
    pub path: PathBuf,
    pub common: PathBuf,
    pub tree: Tree,
    pub index: MemoryFile,
    pub index_time: SystemTime,
    pub ignore_rules: IgnoreRules,
    pub settings: FileSettings,
}

/// How a repository is configured to take working files.
#[derive(Debug, Clone, Copy)]
pub(super) struct FileSettings {
    pub normalises_line_endings: bool,
    pub trusts_modes: bool,
    pub has_links: bool,
}

#[derive(Debug)]
pub(super) struct Snapshot {
    /// The tree that holds the workspace's `.gitattributes` files alone.
    attributes: ObjectId,
    new_files: Vec<RepositoryPath>,
    missing: Vec<MissingFile>,
    conflicts: BTreeSet<RepositoryPath>,
    /// Those that are told as changed, but whose content was not read.
    unshown: HashSet<RepositoryPath>,
    /// The contents that no repository holds.
    stored: HashSet<ObjectId>,
    _held: Vec<MemoryFile>,
}

/// A file that the index knows and the workspace no longer has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingFile {
    pub path: RepositoryPath,
    /// Its content in the index; `None` when the index has none, or more than one.
    pub id: Option<ObjectId>,
}

/// A tracked file as it goes into the index of the read.
struct TrackedFile<'a> {
    entry: &'a IndexEntry,
    mode: u32,
    id: ObjectId,
}

/// What is at the place of a tracked file.
enum Now {
    Unchanged,
    Gone,
    Commit(ObjectId),
    File { mode: u32, data: Data },
    CannotBeRead,
}

enum Data {
    Content(Vec<u8>),
    /// A file that is too large to be held in memory.
    Open(File),
}

impl Snapshot {
    /// Reads the workspace, and leaves an index in the read's neutral directory.
    pub async fn take(
        commits: &CommitReads,
        workspace: &Arc<Workspace>,
    ) -> Result<Self, ReadFailure> {
        let neutral = commits.neutral();
        neutral.clear().map_err(|_| ReadFailure::CannotBeRead)?;

        let call = commits
            .call()
            .variable("GIT_INDEX_FILE", workspace.index.path())
            .print_up_to(MAX_INDEX_BYTES)
            .arguments(["ls-files", "--stage", "--debug", "-z"]);
        let output = commits.git().read(call).await?;
        let entries: Arc<[IndexEntry]> = entries(&output).ok_or(ReadFailure::CannotBeRead)?.into();

        let (new_files, untracked_attributes) =
            look_beside(commits, workspace, Arc::clone(&entries)).await?;
        let mut taking = Taking::new(commits).await?;
        let mut files = taking.tracked_files(workspace, &entries).await?;

        let mut rules: Vec<(&RepositoryPath, ObjectId)> = Vec::new();
        let (paths, contents): (Vec<_>, Vec<_>) = untracked_attributes
            .into_iter()
            .map(|(path, content)| (path, Data::Content(content)))
            .unzip();
        for (path, (id, data)) in paths.iter().zip(hash(commits, contents).await?) {
            rules.push((path, id.clone()));
            taking.store(id, data);
        }
        for file in &files {
            let name = file
                .entry
                .path
                .as_bytes()
                .rsplit(|byte| *byte == b'/')
                .next();
            if name == Some(ATTRIBUTES) && matches!(file.mode, FILE | EXECUTABLE) {
                rules.push((&file.entry.path, file.id.clone()));
            }
        }
        let with_line_endings = taking.with_line_endings(&files);
        taking.hand_over().await?;
        let attributes = attribute_tree(commits, &rules).await?;

        let automatic = workspace.settings.normalises_line_endings;
        taking
            .normalise(&mut files, with_line_endings, &attributes, automatic)
            .await?;
        taking.hand_over().await?;

        let mut index = Vec::new();
        for file in &files {
            add_line(&mut index, file.mode, &file.id, &file.entry.path);
        }
        write_index(commits, neutral.index(), index).await?;

        Ok(Self {
            attributes,
            new_files,
            missing: taking.missing,
            conflicts: entries
                .iter()
                .filter(|entry| entry.is_in_conflict)
                .map(|entry| entry.path.clone())
                .collect(),
            unshown: taking.unshown,
            stored: taking.stored,
            _held: taking.held,
        })
    }

    /// The new files, in the order of their names.
    pub fn new_files(&self) -> &[RepositoryPath] {
        &self.new_files
    }

    /// The missing files, without submodules.
    pub fn missing(&self) -> &[MissingFile] {
        &self.missing
    }

    pub fn is_shown(&self, path: &RepositoryPath) -> bool {
        !self.unshown.contains(path)
    }

    /// A call that sees the snapshot in place of the workspace.
    pub fn call(&self, commits: &CommitReads) -> Call {
        commits
            .call()
            .option(format!("--attr-source={}", self.attributes))
            .variable("GIT_INDEX_FILE", commits.neutral().index())
    }

    /// `changes` with what the index of the read cannot tell.
    pub fn completed(&self, mut changes: Vec<Change>) -> Vec<Change> {
        let mut missing = self.conflicts.clone();
        for change in &mut changes {
            missing.remove(&change.path);
            let is_in_conflict = self.conflicts.contains(&change.path);
            if is_in_conflict {
                change.kind = ChangeKind::Unmerged;
            }
            if is_in_conflict || !self.is_shown(&change.path) {
                change.lines = None;
            }
            let old = change.old.as_ref().and_then(|side| side.id.as_ref());
            if let Some(new) = &mut change.new
                && new.id.as_ref() != old
                && new.id.as_ref().is_some_and(|id| self.stored.contains(id))
            {
                new.id = None;
            }
        }
        changes.extend(missing.into_iter().map(|path| Change {
            kind: ChangeKind::Unmerged,
            path,
            old_path: None,
            old: None,
            new: None,
            lines: None,
        }));
        changes.sort_by(|one, other| one.path.cmp(&other.path));
        changes
    }
}

/// What a snapshot gathers while it is taken.
struct Taking<'a> {
    commits: &'a CommitReads,
    /// The id of a content that stands for all that are not shown. It is like no other.
    placeholder: ObjectId,
    /// What `git` cannot find yet.
    contents: BTreeMap<ObjectId, Vec<u8>>,
    bytes: usize,
    stored: HashSet<ObjectId>,
    unshown: HashSet<RepositoryPath>,
    missing: Vec<MissingFile>,
    held: Vec<MemoryFile>,
}

/// The place of a file in the list of tracked ones, and its content.
type WithContent = (usize, Vec<u8>);

impl<'a> Taking<'a> {
    async fn new(commits: &'a CommitReads) -> Result<Self, ReadFailure> {
        let mut random = [0_u8; 32];
        getrandom::fill(&mut random).map_err(|_| ReadFailure::CannotBeRead)?;
        // Kept to letters, so that it is text without line ends.
        let content = random.map(|byte| b'a' + byte % 16).to_vec();
        let mut hashed = hash(commits, vec![Data::Content(content)]).await?;
        let (placeholder, data) = hashed.pop().ok_or(ReadFailure::CannotBeRead)?;
        let mut taking = Self {
            commits,
            placeholder: placeholder.clone(),
            contents: BTreeMap::new(),
            bytes: 0,
            stored: HashSet::new(),
            unshown: HashSet::new(),
            missing: Vec::new(),
            held: Vec::new(),
        };
        taking.store(placeholder, data);
        Ok(taking)
    }

    /// `false` when it is too much to be held.
    fn store(&mut self, id: ObjectId, data: Data) -> bool {
        let Data::Content(content) = data else {
            return false;
        };
        if self.bytes + content.len() > MAX_CHANGED_BYTES {
            return false;
        }
        self.bytes += content.len();
        self.stored.insert(id.clone());
        self.contents.insert(id, content);
        true
    }

    async fn tracked_files<'b>(
        &mut self,
        workspace: &Arc<Workspace>,
        entries: &'b Arc<[IndexEntry]>,
    ) -> Result<Vec<TrackedFile<'b>>, ReadFailure> {
        let limit = self.commits.git().output_limit;
        let mut files = Vec::with_capacity(entries.len());
        let mut first = 0;
        while first < entries.len() {
            let until = Instant::now() + self.commits.git().call_limit;
            let place = Arc::clone(workspace);
            let all = Arc::clone(entries);
            let read = blocking(move || read_some(&place, &all[first..], limit, until)).await?;
            let read_now = &entries[first..first + read.len()];
            first += read.len();

            let mut to_hash = Vec::new();
            for (entry, now) in read_now.iter().zip(read) {
                let (mode, id) = match now {
                    Now::Gone => {
                        if entry.mode != SUBMODULE {
                            self.missing.push(MissingFile {
                                path: entry.path.clone(),
                                id: entry.id.clone(),
                            });
                        }
                        continue;
                    }
                    Now::File { mode, data } => {
                        to_hash.push(((entry, mode), data));
                        continue;
                    }
                    Now::Commit(id) => (SUBMODULE, id),
                    Now::Unchanged => match &entry.id {
                        Some(id) => (entry.mode, id.clone()),
                        None => continue,
                    },
                    Now::CannotBeRead => {
                        let mode = if entry.mode == SUBMODULE {
                            FILE
                        } else {
                            entry.mode
                        };
                        (mode, self.hide(entry))
                    }
                };
                files.push(TrackedFile { entry, mode, id });
            }
            let (named, data): (Vec<_>, Vec<_>) = to_hash.into_iter().unzip();
            for ((entry, mode), (id, data)) in
                named.into_iter().zip(hash(self.commits, data).await?)
            {
                let is_known = entry.id.as_ref() == Some(&id);
                let id = if is_known || self.store(id.clone(), data) {
                    id
                } else {
                    self.hide(entry)
                };
                files.push(TrackedFile { entry, mode, id });
            }
        }
        Ok(files)
    }

    fn hide(&mut self, entry: &IndexEntry) -> ObjectId {
        self.unshown.insert(entry.path.clone());
        self.placeholder.clone()
    }

    /// The changed files whose line ends `git` may have to compare in another form.
    fn with_line_endings(&self, files: &[TrackedFile<'_>]) -> Vec<WithContent> {
        files
            .iter()
            .enumerate()
            .filter(|(_, file)| {
                matches!(file.mode, FILE | EXECUTABLE) && file.entry.id.as_ref() != Some(&file.id)
            })
            .filter_map(|(position, file)| Some((position, self.contents.get(&file.id)?)))
            .filter(|(_, content)| has_crlf(content))
            .map(|(position, content)| (position, content.clone()))
            .collect()
    }

    /// Lets `git` find what was stored since the last time.
    async fn hand_over(&mut self) -> Result<(), ReadFailure> {
        let contents = std::mem::take(&mut self.contents);
        if contents.is_empty() {
            return Ok(());
        }
        let pack = blocking(move || {
            let (pack, index) = pack(&contents)?;
            Ok([MemoryFile::new(&pack)?, MemoryFile::new(&index)?])
        })
        .await?;
        self.commits
            .neutral()
            .add_pack(&pack)
            .map_err(|_| ReadFailure::CannotBeRead)?;
        self.held.extend(pack);
        Ok(())
    }

    /// Gives `files` the content that `git` would compare, by their attributes.
    async fn normalise(
        &mut self,
        files: &mut [TrackedFile<'_>],
        candidates: Vec<WithContent>,
        attributes: &ObjectId,
        automatic: bool,
    ) -> Result<(), ReadFailure> {
        let paths: Vec<_> = candidates
            .iter()
            .map(|(position, _)| files[*position].entry.path.clone())
            .collect();
        let values = attribute_values(self.commits.git(), &paths, ["text", "crlf", "eol"], || {
            self.commits
                .call()
                .option(format!("--attr-source={attributes}"))
        })
        .await?;

        let mut changed = Vec::new();
        let mut contents = Vec::new();
        for ((position, content), [text, crlf, eol]) in candidates.into_iter().zip(values) {
            let endings = LineEndings::new(&text, &crlf, &eol, automatic);
            let is_normalised = match endings {
                LineEndings::AsTheyAre => false,
                LineEndings::Normalised => true,
                LineEndings::NormalisedForText => is_text(&content),
            };
            if is_normalised {
                changed.push((position, endings));
                contents.push(Data::Content(normalised(&content)));
            }
        }
        for ((position, endings), (id, data)) in
            changed.into_iter().zip(hash(self.commits, contents).await?)
        {
            let file = &mut files[position];
            if file.entry.id.as_ref() == Some(&id) {
                file.id = id;
                continue;
            }
            if endings == LineEndings::NormalisedForText
                && let Some(before) = &file.entry.id
            {
                match self.commits.content(before).await {
                    Ok(before) if has_crlf(&before) && is_text(&before) => continue,
                    // It is too large to look at.
                    Err(ReadFailure::CannotBeRead) => continue,
                    Ok(_) => {}
                    Err(failure) => return Err(failure),
                }
            }
            file.id = if self.store(id.clone(), data) {
                id
            } else {
                self.hide(file.entry)
            };
        }
        Ok(())
    }
}

/// The new files, and the attribute files that the index does not know with their content.
async fn look_beside(
    commits: &CommitReads,
    workspace: &Arc<Workspace>,
    entries: Arc<[IndexEntry]>,
) -> Result<(Vec<RepositoryPath>, Vec<(RepositoryPath, Vec<u8>)>), ReadFailure> {
    let bounds = Bounds {
        until: Instant::now() + commits.git().call_limit,
        names: commits.git().output_limit,
    };
    let workspace = Arc::clone(workspace);
    blocking(move || {
        let tree = &workspace.tree;
        let tracked = Tracked::new(&entries);
        let new_files = new_files(tree, &tracked, &workspace.ignore_rules, bounds)?;

        let directories: BTreeSet<&[u8]> = entries
            .iter()
            .map(|entry| &entry.path)
            .chain(&new_files)
            .flat_map(|path| directories_of(path.as_bytes()))
            .collect();
        let mut attributes = Vec::new();
        for directory in directories.into_iter().map(Some).chain([None]) {
            in_time(bounds.until)?;
            let path = match directory {
                Some(directory) => [directory, b"/", ATTRIBUTES].concat(),
                None => ATTRIBUTES.to_vec(),
            };
            if tracked.contains(&path) {
                continue;
            }
            if let Some(content) = tree.content(OsStr::from_bytes(&path), MAX_RULES_BYTES)? {
                attributes.extend(RepositoryPath::new(&path).map(|path| (path, content)));
            }
        }
        Ok((new_files, attributes))
    })
    .await
}

/// Looks at the first of `entries`, as many as one call can take.
fn read_some(
    workspace: &Workspace,
    entries: &[IndexEntry],
    limit: u64,
    until: Instant,
) -> io::Result<Vec<Now>> {
    let mut read = Vec::new();
    let (mut files, mut bytes) = (0, 0);
    for entry in entries {
        if files == FILES_AT_ONCE || bytes >= BYTES_AT_ONCE {
            break;
        }
        in_time(until)?;
        let now = look_at(workspace, entry, limit)?;
        if let Now::File { data, .. } = &now {
            files += 1;
            if let Data::Content(content) = data {
                bytes += content.len();
            }
        }
        read.push(now);
    }
    Ok(read)
}

fn look_at(workspace: &Workspace, entry: &IndexEntry, limit: u64) -> io::Result<Now> {
    let path = entry.path.as_os_str();
    let tree = &workspace.tree;
    if entry.is_unchanged(|| tree.stat(path).ok(), workspace.index_time) {
        return Ok(Now::Unchanged);
    }
    let (file, size, is_executable) = match tree.find(path) {
        Ok(Found::File {
            file,
            size,
            is_executable,
        }) => (file, size, is_executable),
        Ok(Found::Link(target)) => {
            return Ok(Now::File {
                mode: LINK,
                data: Data::Content(target),
            });
        }
        Ok(Found::Directory) if entry.mode == SUBMODULE => {
            let commit = submodules::commit(tree, &workspace.path, &workspace.common, &entry.path);
            return Ok(match commit.ok().flatten().or_else(|| entry.id.clone()) {
                Some(id) => Now::Commit(id),
                None => Now::CannotBeRead,
            });
        }
        Ok(Found::Directory) => return Ok(Now::Gone),
        Err(error) if is_absent(&error) => return Ok(Now::Gone),
        Err(error) => {
            return match error.kind() {
                io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported => {
                    Ok(Now::CannotBeRead)
                }
                _ => Err(error),
            };
        }
    };
    let settings = workspace.settings;
    let mode = if entry.mode == LINK && !settings.has_links {
        LINK
    } else if !settings.trusts_modes {
        if entry.mode == EXECUTABLE {
            EXECUTABLE
        } else {
            FILE
        }
    } else if is_executable {
        EXECUTABLE
    } else {
        FILE
    };
    let data = if size > limit {
        Data::Open(file)
    } else {
        match read_up_to(file, limit)? {
            Some(content) => Data::Content(content),
            // It grows at this moment.
            None => return Ok(Now::CannotBeRead),
        }
    };
    Ok(Now::File { mode, data })
}

/// Gives each of `data` its id, in their order.
async fn hash(
    commits: &CommitReads,
    data: Vec<Data>,
) -> Result<Vec<(ObjectId, Data)>, ReadFailure> {
    let mut hashed = Vec::with_capacity(data.len());
    let mut left = data.into_iter();
    loop {
        let now: Vec<Data> = left.by_ref().take(FILES_AT_ONCE).collect();
        if now.is_empty() {
            return Ok(hashed);
        }
        let (now, input, held) = blocking(move || {
            let mut held = Vec::new();
            let mut input = Vec::new();
            for data in &now {
                let path = match data {
                    Data::Content(content) => {
                        let file = MemoryFile::new(content)?;
                        let path = file.path();
                        held.push(file);
                        path
                    }
                    Data::Open(file) => path_of(file),
                };
                input.extend(path.as_os_str().as_bytes());
                input.push(b'\n');
            }
            Ok((now, input, held))
        })
        .await?;
        let call = commits
            .call()
            .arguments(["hash-object", "--no-filters", "--stdin-paths"])
            .input(input);
        let output = commits.git().read(call).await?;
        drop(held);
        let ids: Vec<_> = lines(&output)
            .into_iter()
            .map(ObjectId::from_bytes)
            .collect::<Option<_>>()
            .ok_or(ReadFailure::CannotBeRead)?;
        if ids.len() != now.len() {
            return Err(ReadFailure::CannotBeRead);
        }
        hashed.extend(ids.into_iter().zip(now));
    }
}

/// Writes a tree of the attribute files, which holds their names and ids.
async fn attribute_tree(
    commits: &CommitReads,
    rules: &[(&RepositoryPath, ObjectId)],
) -> Result<ObjectId, ReadFailure> {
    let mut index = Vec::new();
    for (path, id) in rules {
        add_line(&mut index, FILE, id, path);
    }
    let place = commits.neutral().attribute_index();
    write_index(commits, place.clone(), index).await?;
    let call = commits
        .call_without_repository_objects()
        .variable("GIT_INDEX_FILE", place)
        .arguments(["write-tree", "--missing-ok"]);
    let output = commits.git().read(call).await?;
    ObjectId::from_bytes(output.trim_ascii_end()).ok_or(ReadFailure::CannotBeRead)
}

async fn write_index(
    commits: &CommitReads,
    place: PathBuf,
    lines: Vec<u8>,
) -> Result<(), ReadFailure> {
    let call = commits
        .call()
        .variable("GIT_INDEX_FILE", place)
        .arguments(["update-index", "-z", "--index-info"])
        .input(lines);
    commits.git().read(call).await.map(drop)
}

fn in_time(until: Instant) -> io::Result<()> {
    if Instant::now() > until {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(())
}
