//! What a list of changes and a list of attributes hold, and how `git` prints them.

use std::collections::HashMap;

use super::commits::ObjectId;
use super::files::RepositoryPath;

const SUBMODULE: u32 = 0o160_000;
const LINK: u32 = 0o120_000;

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: RepositoryPath,
    /// The path before a rename.
    pub old_path: Option<RepositoryPath>,
    /// The file before the change; `None` for a new one.
    pub old: Option<Side>,
    /// The file after the change; `None` for a deleted one.
    pub new: Option<Side>,
    /// `None` for a file in conflict, and for a working file that was not read.
    pub lines: Option<Lines>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    pub mode: u32,
    /// `None` for a working file, unless it is known to be the same as before.
    pub id: Option<ObjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    TypeChanged,
    Unmerged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    Counted { added: u64, removed: u64 },
    Binary,
}

impl Change {
    /// Whether it is another commit of a submodule, which is never looked into.
    #[must_use]
    pub fn is_submodule(&self) -> bool {
        self.has_mode(SUBMODULE)
    }

    #[must_use]
    pub fn is_link(&self) -> bool {
        self.has_mode(LINK)
    }

    fn has_mode(&self, mode: u32) -> bool {
        [&self.old, &self.new]
            .into_iter()
            .flatten()
            .any(|side| side.mode == mode)
    }
}

/// The two attributes of a file that decide whether it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attributes {
    pub path: RepositoryPath,
    /// The name of its filter.
    pub filter: Option<String>,
    /// Whether it is marked as generated.
    pub generated: bool,
}

impl Attributes {
    /// From the values of `filter` and `linguist-generated`.
    pub(super) fn new(path: RepositoryPath, filter: &[u8], generated: &[u8]) -> Self {
        Self {
            path,
            filter: (!matches!(filter, b"unspecified" | b"unset"))
                .then(|| String::from_utf8_lossy(filter).into_owned()),
            generated: matches!(generated, b"set" | b"true"),
        }
    }
}

/// The changes in the output of `--raw --numstat --no-abbrev -z`; `None` when it is no such output.
pub(super) fn changes(output: &[u8]) -> Option<Vec<Change>> {
    let mut fields = fields(output)?.into_iter().peekable();
    let mut changes: Vec<Change> = Vec::new();
    while let Some(entry) = fields.next_if(|field| field.starts_with(b":")) {
        let entry = std::str::from_utf8(&entry[1..]).ok()?;
        let [old_mode, new_mode, old_id, new_id, status] =
            <[&str; 5]>::try_from(entry.split(' ').collect::<Vec<_>>()).ok()?;
        let kind = match status.as_bytes().first()? {
            b'A' => ChangeKind::Added,
            b'M' => ChangeKind::Modified,
            b'D' => ChangeKind::Deleted,
            b'R' => ChangeKind::Renamed,
            b'T' => ChangeKind::TypeChanged,
            _ => return None,
        };
        let first = RepositoryPath::new(fields.next()?)?;
        let (path, old_path) = if kind == ChangeKind::Renamed {
            (RepositoryPath::new(fields.next()?)?, Some(first))
        } else {
            (first, None)
        };
        changes.push(Change {
            kind,
            path,
            old_path,
            old: side(mode(old_mode)?, ObjectId::new(old_id)?),
            new: side(mode(new_mode)?, ObjectId::new(new_id)?),
            lines: None,
        });
    }

    let mut counts = HashMap::new();
    while let Some(entry) = fields.next() {
        let mut parts = entry.splitn(3, |byte| *byte == b'\t');
        let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
        // The two names of a rename follow in fields of their own.
        let path = if path.is_empty() {
            fields.next()?;
            fields.next()?
        } else {
            path
        };
        let lines = if added == b"-" && removed == b"-" {
            Lines::Binary
        } else {
            Lines::Counted {
                added: number(added)?,
                removed: number(removed)?,
            }
        };
        counts.insert(path, lines);
    }
    for change in &mut changes {
        change.lines = counts.get(change.path.as_bytes()).copied();
    }
    Some(changes)
}

fn mode(digits: &str) -> Option<u32> {
    u32::from_str_radix(digits, 8).ok()
}

/// A mode of 0 stands for no file.
fn side(mode: u32, id: ObjectId) -> Option<Side> {
    (mode != 0).then(|| Side {
        mode,
        id: (!id.is_null()).then_some(id),
    })
}

fn number(digits: &[u8]) -> Option<u64> {
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// The values in the output of `check-attr -z` for `names` and `paths`.
pub(super) fn values<const N: usize>(
    output: &[u8],
    paths: &[RepositoryPath],
    names: [&str; N],
) -> Option<Vec<[Vec<u8>; N]>> {
    let fields = fields(output)?;
    let (answers, []) = fields.as_chunks::<3>() else {
        return None;
    };
    if answers.len() != paths.len() * N {
        return None;
    }
    let mut answers = answers.iter();
    let mut value_of = |path: &RepositoryPath, name: &str| {
        let [answered_path, answered_name, value] = answers.next()?;
        (*answered_path == path.as_bytes() && *answered_name == name.as_bytes())
            .then(|| value.to_vec())
    };
    paths
        .iter()
        .map(|path| {
            let values: Option<Vec<_>> = names.iter().map(|name| value_of(path, name)).collect();
            values?.try_into().ok()
        })
        .collect()
}

/// The parts of an output in which a NUL ends each.
pub(super) fn fields(output: &[u8]) -> Option<Vec<&[u8]>> {
    if output.is_empty() {
        return Some(Vec::new());
    }
    Some(
        output
            .strip_suffix(b"\0")?
            .split(|byte| *byte == 0)
            .collect(),
    )
}
