//! The files of a comparison, and what is told of each.

use std::collections::{BTreeSet, HashMap};
use std::ops::Bound;

use board_core::task_changes::{DenyList, is_folded};
use futures_util::{StreamExt, stream};

use super::ChangesFailure;
use super::answer::{ChangedFile, Diff, FileKind, Withheld};
use super::budget::Budget;
use super::comparison::Comparison;
use super::gone_secrets::GoneSecrets;
use super::limits::Limits;
use super::new_file_patch::{count_lines, patch};
use crate::repository_reads::{
    Attributes, Change, ChangeKind, Lines, NewFile, ObjectId, ReadFailure, RepositoryPath,
};

/// The largest diff that is shown, by its lines added and removed and by its bytes.
pub const MAX_DIFF_LINES: u64 = 2_000;
pub const MAX_DIFF_BYTES: usize = 200_000;

/// How many diffs `git` is asked for at the same time.
const DIFF_CALLS_AT_ONCE: usize = 4;

/// How many of its first bytes tell whether a file is text; `git` looks at as many.
const LOOKED_AT: usize = 8_000;

const FILE_MODE: &str = "100644";
const EXECUTABLE_MODE: &str = "100755";
const LINK_MODE: &str = "120000";

/// One file of a comparison, before anything but its names and numbers is looked at.
#[derive(Debug)]
pub struct Entry {
    path: RepositoryPath,
    /// `None` for a file that version control has not seen.
    change: Option<Change>,
    /// Whether another changed file lies below one of its names. `git` takes a path for all that
    /// is below it too, so a diff of this file would hold that one.
    has_files_below: bool,
}

impl Entry {
    pub const fn change(&self) -> Option<&Change> {
        self.change.as_ref()
    }

    fn old_path(&self) -> Option<&RepositoryPath> {
        self.change.as_ref()?.old_path.as_ref()
    }

    fn names(&self) -> impl Iterator<Item = &RepositoryPath> {
        [Some(&self.path), self.old_path()].into_iter().flatten()
    }
}

/// Where the diff of a file comes from.
#[derive(Debug)]
pub enum Source {
    /// It is never asked for.
    Nowhere,
    Git {
        path: RepositoryPath,
        old_path: Option<RepositoryPath>,
    },
    /// It is made already.
    Made(String),
}

impl Source {
    async fn diff(
        self,
        comparison: Comparison<'_>,
        secrets: &GoneSecrets,
    ) -> Result<Diff, ReadFailure> {
        let withheld = Diff::NotShown {
            reason: Withheld::DenyList,
        };
        let text = match self {
            Self::Nowhere => {
                return Ok(Diff::NotShown {
                    reason: Withheld::NotRead,
                });
            }
            Self::Made(_) | Self::Git { .. } if secrets.is_uncertain() => return Ok(withheld),
            Self::Made(text) => text,
            Self::Git { path, old_path } => {
                match comparison.patch(&path, old_path.as_ref()).await {
                    Ok(patch) if patch.len() <= MAX_DIFF_BYTES => {
                        String::from_utf8_lossy(&patch).into_owned()
                    }
                    Ok(_) | Err(ReadFailure::CannotBeRead) => return Ok(Diff::TooLarge),
                    Err(failure) => return Err(failure),
                }
            }
        };
        Ok(if secrets.may_be_in(&text) {
            withheld
        } else {
            Diff::Shown { text }
        })
    }
}

#[derive(Debug)]
pub struct Described {
    pub file: ChangedFile,
    pub source: Source,
}

/// The changed and the new files, in the order of their paths.
pub async fn entries(comparison: Comparison<'_>) -> Result<Vec<Entry>, ReadFailure> {
    let changes = comparison.changes().await?;
    let new_files = comparison.new_files().await?;
    let with_files_below = with_files_below(&changes);
    let mut entries: Vec<_> = changes
        .into_iter()
        .zip(with_files_below)
        .map(|(change, has_files_below)| Entry {
            path: change.path.clone(),
            change: Some(change),
            has_files_below,
        })
        .chain(new_files.into_iter().map(|path| Entry {
            path,
            change: None,
            has_files_below: false,
        }))
        .collect();
    entries.sort_by(|one, other| one.path.cmp(&other.path));
    Ok(entries)
}

/// For each of `changes`, whether another one lies below its name or its old name.
fn with_files_below(changes: &[Change]) -> Vec<bool> {
    let names: BTreeSet<&[u8]> = changes
        .iter()
        .flat_map(|change| [Some(&change.path), change.old_path.as_ref()])
        .flatten()
        .map(RepositoryPath::as_bytes)
        .collect();
    let is_directory = |name: &RepositoryPath| {
        let directory = [name.as_bytes(), b"/"].concat();
        names
            .range::<[u8], _>((Bound::Included(directory.as_slice()), Bound::Unbounded))
            .next()
            .is_some_and(|next| next.starts_with(&directory))
    };
    changes
        .iter()
        .map(|change| {
            is_directory(&change.path) || change.old_path.as_ref().is_some_and(is_directory)
        })
        .collect()
}

/// What is told of `entries`, without the diffs that are still to be asked for.
pub async fn describe(
    comparison: Comparison<'_>,
    entries: Vec<Entry>,
    deny: &DenyList,
    limits: &Limits,
) -> Result<Vec<Described>, ReadFailure> {
    let attributes = attributes_of(comparison, &entries).await?;
    let mut allowance = Allowance {
        files: limits.new_files,
        bytes: limits.new_bytes,
    };
    let mut described = Vec::with_capacity(entries.len());
    let mut binaries = Vec::new();
    for (index, entry) in entries.into_iter().enumerate() {
        let marks = Marks::of(&entry, &attributes, deny);
        let Some(change) = entry.change else {
            described.push(new_file(comparison, &entry.path, &marks, &mut allowance).await?);
            continue;
        };
        let is_listed = index < limits.files;
        let has_files_below = entry.has_files_below;
        let diff = state(comparison, &change, &marks, has_files_below, is_listed).await;
        if is_listed && matches!(diff, Diff::Binary { .. }) {
            binaries.push(BinaryContents {
                index,
                before: change.old.as_ref().and_then(|side| side.id.clone()),
                after: change.new.as_ref().and_then(|side| side.id.clone()),
            });
        }
        described.push(changed_file(change, &marks, diff));
    }
    add_sizes(comparison, &mut described, &binaries).await?;
    Ok(described)
}

/// What the names of a file say of it.
struct Marks {
    withheld: Option<Withheld>,
    is_filtered: bool,
    is_folded: bool,
}

impl Marks {
    fn of(
        entry: &Entry,
        attributes: &HashMap<RepositoryPath, Attributes>,
        deny: &DenyList,
    ) -> Self {
        let is_filtered = entry.names().any(|name| {
            attributes
                .get(name)
                .is_some_and(|given| given.filter.is_some())
        });
        let path = entry.path.as_bytes();
        let withheld = if deny.denies(path, entry.old_path().map(RepositoryPath::as_bytes)) {
            Some(Withheld::DenyList)
        } else {
            is_filtered.then_some(Withheld::Filter)
        };
        Self {
            withheld,
            is_filtered,
            is_folded: is_folded(path)
                || attributes
                    .get(&entry.path)
                    .is_some_and(|given| given.generated),
        }
    }

    /// The state of a diff that may be shown, before it is asked for.
    const fn unasked(&self) -> Diff {
        if self.is_folded {
            Diff::Folded
        } else {
            Diff::OnRequest
        }
    }
}

async fn attributes_of(
    comparison: Comparison<'_>,
    entries: &[Entry],
) -> Result<HashMap<RepositoryPath, Attributes>, ReadFailure> {
    let names: BTreeSet<_> = entries.iter().flat_map(Entry::names).collect();
    if names.is_empty() {
        return Ok(HashMap::new());
    }
    let names: Vec<_> = names.into_iter().cloned().collect();
    let attributes = comparison.attributes(&names).await?;
    Ok(attributes
        .into_iter()
        .map(|given| (given.path.clone(), given))
        .collect())
}

/// The state of the diff of a file that version control knows. The sizes of a binary one are only
/// those of working files.
async fn state(
    comparison: Comparison<'_>,
    change: &Change,
    marks: &Marks,
    has_files_below: bool,
    is_listed: bool,
) -> Diff {
    let not_shown = |reason| Diff::NotShown { reason };
    if let Some(reason) = marks.withheld {
        return not_shown(reason);
    }
    if change.is_submodule() {
        return not_shown(Withheld::Submodule);
    }
    if change.kind == ChangeKind::Unmerged {
        return not_shown(Withheld::Conflict);
    }
    match change.lines {
        None => {
            let size = if is_listed {
                comparison.working_size(&change.path).await
            } else {
                None
            };
            if size.is_some_and(|size| size > MAX_DIFF_BYTES as u64) {
                Diff::TooLarge
            } else {
                not_shown(Withheld::NotRead)
            }
        }
        Some(Lines::Binary) => {
            let is_working_file = change.new.as_ref().is_some_and(|side| side.id.is_none());
            let after = if is_listed && is_working_file {
                comparison.working_size(&change.path).await
            } else {
                None
            };
            Diff::Binary {
                before: None,
                after,
            }
        }
        Some(Lines::Counted { added, removed }) => {
            if added.saturating_add(removed) > MAX_DIFF_LINES {
                Diff::TooLarge
            } else if has_files_below {
                not_shown(Withheld::Directory)
            } else {
                marks.unasked()
            }
        }
    }
}

fn changed_file(change: Change, marks: &Marks, diff: Diff) -> Described {
    let counts = match change.lines {
        Some(Lines::Counted { added, removed })
            if !marks.is_filtered && !change.is_submodule() =>
        {
            Some((added, removed))
        }
        _ => None,
    };
    let file = ChangedFile {
        path: lossy(&change.path),
        old_path: change.old_path.as_ref().map(lossy),
        kind: change.kind.into(),
        added: counts.map(|(added, _)| added),
        removed: counts.map(|(_, removed)| removed),
        diff,
    };
    let source = if file.diff.is_kept_back() {
        Source::Git {
            path: change.path,
            old_path: change.old_path,
        }
    } else {
        Source::Nowhere
    };
    Described { file, source }
}

/// How much may still be read of new files.
struct Allowance {
    files: usize,
    bytes: usize,
}

/// What is told of a file that version control has not seen. A withheld one is not read.
async fn new_file(
    comparison: Comparison<'_>,
    path: &RepositoryPath,
    marks: &Marks,
    allowance: &mut Allowance,
) -> Result<Described, ReadFailure> {
    let (added, diff, source) = if let Some(reason) = marks.withheld {
        (None, Diff::NotShown { reason }, Source::Nowhere)
    } else if let Some(read) = read_new_file(comparison, path, allowance).await? {
        added_file(path, &read, marks)
    } else {
        let reason = Withheld::NotRead;
        (None, Diff::NotShown { reason }, Source::Nowhere)
    };
    let file = ChangedFile {
        path: lossy(path),
        old_path: None,
        kind: FileKind::Added,
        added,
        removed: added.map(|_| 0),
        diff,
    };
    Ok(Described { file, source })
}

/// `None` for a file that cannot be read, and once the allowance is used up.
async fn read_new_file(
    comparison: Comparison<'_>,
    path: &RepositoryPath,
    allowance: &mut Allowance,
) -> Result<Option<NewFile>, ReadFailure> {
    if allowance.files == 0 || allowance.bytes == 0 {
        return Ok(None);
    }
    allowance.files -= 1;
    match comparison.new_file(path).await {
        Ok(read) => {
            if let NewFile::File {
                content: Some(content),
                ..
            } = &read
            {
                allowance.bytes = allowance.bytes.saturating_sub(content.len());
            }
            Ok(Some(read))
        }
        Err(ReadFailure::CannotBeRead) => Ok(None),
        Err(failure) => Err(failure),
    }
}

/// The count of lines, the state and the diff of a new file that was read.
fn added_file(path: &RepositoryPath, read: &NewFile, marks: &Marks) -> (Option<u64>, Diff, Source) {
    let (mode, content) = match read {
        NewFile::File { content: None, .. } => return (None, Diff::TooLarge, Source::Nowhere),
        NewFile::File {
            size,
            content: Some(content),
            ..
        } if content.iter().take(LOOKED_AT).any(|byte| *byte == 0) => {
            let sizes = Diff::Binary {
                before: None,
                after: Some(*size),
            };
            return (None, sizes, Source::Nowhere);
        }
        NewFile::File {
            is_executable: true,
            content: Some(content),
            ..
        } => (EXECUTABLE_MODE, content),
        NewFile::File {
            content: Some(content),
            ..
        } => (FILE_MODE, content),
        NewFile::Link { target } => (LINK_MODE, target),
    };
    let lines = count_lines(content);
    if lines > MAX_DIFF_LINES || content.len() > MAX_DIFF_BYTES {
        return (Some(lines), Diff::TooLarge, Source::Nowhere);
    }
    let text = patch(path.as_bytes(), mode, content);
    if text.len() > MAX_DIFF_BYTES {
        return (Some(lines), Diff::TooLarge, Source::Nowhere);
    }
    (Some(lines), marks.unasked(), Source::Made(text))
}

/// The committed contents of a binary file, by its place in the list.
struct BinaryContents {
    index: usize,
    before: Option<ObjectId>,
    after: Option<ObjectId>,
}

async fn add_sizes(
    comparison: Comparison<'_>,
    described: &mut [Described],
    binaries: &[BinaryContents],
) -> Result<(), ReadFailure> {
    let contents: Vec<_> = binaries
        .iter()
        .flat_map(|binary| [&binary.before, &binary.after])
        .flatten()
        .cloned()
        .collect();
    if contents.is_empty() {
        return Ok(());
    }
    let mut sizes = comparison.sizes(&contents).await?.into_iter();
    for binary in binaries {
        let of_before = binary.before.as_ref().and_then(|_| sizes.next());
        let of_after = binary.after.as_ref().and_then(|_| sizes.next());
        if let Diff::Binary { before, after } = &mut described[binary.index].file.diff {
            *before = of_before;
            *after = of_after.or(*after);
        }
    }
    Ok(())
}

/// Adds the diffs to `files`, the first ones first, until `budget` is used up or `git` was asked
/// for `most` of them. `sources` tells for each of the files where its diff comes from.
pub async fn add_diffs(
    comparison: Comparison<'_>,
    files: &mut [ChangedFile],
    sources: Vec<Source>,
    secrets: &GoneSecrets,
    most: usize,
    budget: &mut Budget,
) -> Result<(), ReadFailure> {
    let mut calls = 0;
    let wanted: Vec<_> = files
        .iter()
        .zip(sources)
        .enumerate()
        .filter(|(_, (file, _))| file.diff == Diff::OnRequest)
        .map(|(index, (_, source))| (index, source))
        .take_while(|(_, source)| {
            calls += usize::from(matches!(source, Source::Git { .. }));
            calls <= most
        })
        .collect();
    let mut diffs = stream::iter(wanted)
        .map(|(index, source)| async move { (index, source.diff(comparison, secrets).await) })
        .buffered(DIFF_CALLS_AT_ONCE);
    while let Some((index, diff)) = diffs.next().await {
        let diff = diff?;
        if !budget.spend(&diff) {
            break;
        }
        files[index].diff = diff;
    }
    Ok(())
}

/// What is told of the one of `entries` whose path is `path`, without its diff.
pub async fn describe_one(
    comparison: Comparison<'_>,
    entries: Vec<Entry>,
    path: &RepositoryPath,
    deny: &DenyList,
    limits: &Limits,
) -> Result<Described, ChangesFailure> {
    let entry = entries
        .into_iter()
        .find(|entry| entry.path == *path)
        .ok_or(ChangesFailure::NotInList)?;
    describe(comparison, vec![entry], deny, limits)
        .await?
        .pop()
        .ok_or(ChangesFailure::NotInList)
}

/// The file with its diff, which has to be one that is kept back.
pub async fn with_diff(
    comparison: Comparison<'_>,
    Described { mut file, source }: Described,
    secrets: &GoneSecrets,
    limits: &Limits,
) -> Result<ChangedFile, ReadFailure> {
    file.diff = source.diff(comparison, secrets).await?;
    // The text may take several times its length in JSON.
    if !Budget::new(limits.answer_bytes).spend(&file) {
        file.diff = Diff::TooLarge;
    }
    Ok(file)
}

fn lossy(path: &RepositoryPath) -> String {
    String::from_utf8_lossy(path.as_bytes()).into_owned()
}
