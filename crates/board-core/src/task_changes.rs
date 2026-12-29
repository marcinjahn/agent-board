//! The rules of what a task and a phase have changed: which files may be shown, which commits are
//! theirs and where those are on the hosting site. Nothing here reads a disk or runs a program.

mod branch_name;
mod commit_id;
mod links;
mod paths;
mod range;

pub use self::branch_name::BranchName;
pub use self::commit_id::CommitId;
pub use self::links::HostedRepository;
pub use self::paths::{DenyList, PatternError, is_conflicted, is_folded};
pub use self::range::{BaseOrigin, Commit, NotRecorded, Range, RecordedPhase, RecordedTask};
