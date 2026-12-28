//! What the index of a workspace says of its files.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustix::fs::Stat;

use super::commits::ObjectId;
use super::files::RepositoryPath;

/// The bits that `git` has in its memory for an entry, as it prints them.
const ASSUMED_UNCHANGED: u32 = 0x8000;
const ONLY_INTENDED: u32 = 1 << 29;
const NOT_CHECKED_OUT: u32 = 1 << 30;

/// One file that the index knows.
#[derive(Debug, Clone)]
pub(super) struct IndexEntry {
    pub path: RepositoryPath,
    pub mode: u32,
    /// `None` when it has no content of its own: for a file in conflict, or one that is only
    /// intended to be added.
    pub id: Option<ObjectId>,
    pub is_in_conflict: bool,
    /// Whether the user has told `git` not to look at the file.
    is_not_looked_at: bool,
    known: KnownStat,
}

/// What the file was like when the index took it, each number cut to 32 bits.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KnownStat {
    changed: (u32, u32),
    modified: (u32, u32),
    inode: u32,
    user: u32,
    group: u32,
    size: u32,
}

impl IndexEntry {
    /// Whether the file is as the index has it, by what the system tells of it. `false` says only
    /// that its content has to be compared.
    pub fn is_unchanged(
        &self,
        stat: impl FnOnce() -> Option<Stat>,
        index_time: SystemTime,
    ) -> bool {
        if self.id.is_none() {
            return false;
        }
        if self.is_not_looked_at {
            return true;
        }
        let Some(known) = stat().and_then(|stat| KnownStat::of(&stat, self.mode)) else {
            return false;
        };
        let (seconds, nanoseconds) = known.modified;
        // A file as young as the index can have changed after it was taken.
        let is_older = UNIX_EPOCH + Duration::new(seconds.into(), nanoseconds) < index_time;
        is_older && known == self.known
    }
}

impl KnownStat {
    /// `None` when the file has another mode than `mode`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the index holds the low 32 bits"
    )]
    fn of(stat: &Stat, mode: u32) -> Option<Self> {
        let is_executable = stat.st_mode & 0o100 != 0;
        let has_mode = match mode {
            0o100_644 => stat.st_mode & 0o170_000 == 0o100_000 && !is_executable,
            0o100_755 => stat.st_mode & 0o170_000 == 0o100_000 && is_executable,
            0o120_000 => stat.st_mode & 0o170_000 == 0o120_000,
            _ => false,
        };
        has_mode.then_some(Self {
            changed: (stat.st_ctime as u32, stat.st_ctime_nsec as u32),
            modified: (stat.st_mtime as u32, stat.st_mtime_nsec as u32),
            inode: stat.st_ino as u32,
            user: stat.st_uid,
            group: stat.st_gid,
            size: stat.st_size as u32,
        })
    }
}

/// The entries in the output of `ls-files --stage --debug -z`, a file in conflict once; `None`
/// when it is no such output.
pub(super) fn entries(mut output: &[u8]) -> Option<Vec<IndexEntry>> {
    const LINES: usize = 5;
    let mut entries: Vec<IndexEntry> = Vec::new();
    while !output.is_empty() {
        let name_end = output.iter().position(|byte| *byte == 0)?;
        let (named, rest) = (&output[..name_end], &output[name_end + 1..]);
        let known_end = rest
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .nth(LINES - 1)?
            .0;
        let (known, flags) = known(std::str::from_utf8(&rest[..known_end]).ok()?)?;
        output = &rest[known_end + 1..];

        let tab = named.iter().position(|byte| *byte == b'\t')?;
        let path = RepositoryPath::new(&named[tab + 1..])?;
        let [mode, id, stage] = <[&str; 3]>::try_from(
            std::str::from_utf8(&named[..tab])
                .ok()?
                .split(' ')
                .collect::<Vec<_>>(),
        )
        .ok()?;
        if entries.last().is_some_and(|last| last.path == path) {
            continue;
        }
        let is_in_conflict = stage != "0";
        let has_content = !is_in_conflict && flags & ONLY_INTENDED == 0;
        let id = ObjectId::new(id)?;
        entries.push(IndexEntry {
            path,
            mode: u32::from_str_radix(mode, 8).ok()?,
            id: has_content.then_some(id),
            is_in_conflict,
            is_not_looked_at: flags & (ASSUMED_UNCHANGED | NOT_CHECKED_OUT) != 0,
            known,
        });
    }
    Some(entries)
}

fn known(lines: &str) -> Option<(KnownStat, u32)> {
    let words: Vec<&str> = lines
        .split([' ', '\t', '\n', ':'])
        .filter(|word| !word.is_empty())
        .collect();
    let [
        "ctime",
        changed,
        changed_part,
        "mtime",
        modified,
        modified_part,
        "dev",
        _,
        "ino",
        inode,
        "uid",
        user,
        "gid",
        group,
        "size",
        size,
        "flags",
        flags,
    ] = words[..]
    else {
        return None;
    };
    let known = KnownStat {
        changed: (changed.parse().ok()?, changed_part.parse().ok()?),
        modified: (modified.parse().ok()?, modified_part.parse().ok()?),
        inode: inode.parse().ok()?,
        user: user.parse().ok()?,
        group: group.parse().ok()?,
        size: size.parse().ok()?,
    };
    Some((known, u32::from_str_radix(flags, 16).ok()?))
}

/// Adds an entry as `update-index -z --index-info` takes it.
pub(super) fn add_line(lines: &mut Vec<u8>, mode: u32, id: &ObjectId, path: &RepositoryPath) {
    lines.extend(format!("{mode:06o} {id}\t").bytes());
    lines.extend(path.as_bytes());
    lines.push(0);
}
