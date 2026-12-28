//! Which commits between a base and a head are a phase's, and which of them is a task's.

use serde::Serialize;

use super::CommitId;
use crate::commit_address::CommitAddress;

/// What a plan records of a phase that its changes are found with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordedPhase {
    /// The absolute path of its repository.
    pub repository: Option<String>,
    pub base: Option<CommitId>,
    pub in_progress: bool,
    pub commit_url: Option<CommitAddress>,
    pub pr_url: Option<String>,
    /// Its tasks, those no longer part of the plan included: their commits are the phase's too.
    pub tasks: Vec<RecordedTask>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordedTask {
    pub id: String,
    /// Whether it is done and was to leave a commit with content.
    pub completed_implementation: bool,
    pub base: Option<CommitId>,
    pub commit: Option<CommitId>,
    /// The subject its commit is to have.
    pub message: Option<String>,
}

/// Why changes are not known to the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
pub enum NotRecorded {
    #[error("the base does not fit its commits")]
    BaseDoesNotFit,
    #[error("the base is not recorded")]
    BaseNotRecorded,
    #[error("no commit of the task is found")]
    CommitNotFound,
    #[error("no workspace and no commit are known")]
    NothingKnown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: CommitId,
    pub parents: Vec<CommitId>,
    pub subject: String,
}

/// Where the base of a range is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseOrigin {
    Recorded,
    /// Worked out as a merge base, which may lie within the phase's own commits.
    Derived,
}

/// The commits reachable from a head and not from a base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    pub base_is_ancestor: bool,
    pub commits: Vec<Commit>,
}

impl Range {
    /// Whether the range can be taken as the commits of the phase with these tasks: nothing in it
    /// is another's, and with a derived base none of the finished work is missing.
    #[must_use]
    pub fn is_trusted(&self, base: BaseOrigin, tasks: &[RecordedTask]) -> bool {
        let is_of_a_task = |commit: &Commit| {
            tasks
                .iter()
                .any(|task| task.message.as_deref() == Some(commit.subject.as_str()))
        };
        self.base_is_ancestor
            && !self.commits.is_empty()
            && self.commits.iter().all(is_of_a_task)
            && (base == BaseOrigin::Recorded || self.holds_the_finished_work(tasks))
    }

    fn holds_the_finished_work(&self, tasks: &[RecordedTask]) -> bool {
        tasks
            .iter()
            .filter(|task| task.completed_implementation)
            .all(|task| self.with_subject_of(task).next().is_some())
    }

    fn with_subject_of<'a>(&'a self, task: &'a RecordedTask) -> impl Iterator<Item = &'a Commit> {
        self.commits
            .iter()
            .filter(|commit| task.message.as_deref() == Some(commit.subject.as_str()))
    }

    /// The task's commit: the only one with its subject, else the recorded one if it is in the
    /// range, since an id recorded before a rewrite names an old version. `None` also when the
    /// recorded base of the task is not the parent of that commit.
    #[must_use]
    pub fn commit_of<'a>(&'a self, task: &'a RecordedTask) -> Option<&'a Commit> {
        let mut named = self.with_subject_of(task);
        let only = match (named.next(), named.next()) {
            (Some(commit), None) => Some(commit),
            _ => None,
        };
        let commit = only.or_else(|| {
            let recorded = task.commit.as_ref()?;
            self.commits.iter().find(|commit| commit.id == *recorded)
        })?;
        task.base
            .as_ref()
            .is_none_or(|base| commit.parents.contains(base))
            .then_some(commit)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn id(digit: char) -> CommitId {
        CommitId::from_text(&digit.to_string().repeat(40)).expect("an id")
    }

    fn commit(digit: char, parent: char, subject: &str) -> Commit {
        Commit {
            id: id(digit),
            parents: vec![id(parent)],
            subject: subject.to_owned(),
        }
    }

    fn range(commits: Vec<Commit>) -> Range {
        Range {
            base_is_ancestor: true,
            commits,
        }
    }

    fn task(message: &str) -> RecordedTask {
        RecordedTask {
            id: message.to_owned(),
            completed_implementation: true,
            message: Some(message.to_owned()),
            ..RecordedTask::default()
        }
    }

    fn verification(message: &str) -> RecordedTask {
        RecordedTask {
            completed_implementation: false,
            ..task(message)
        }
    }

    fn two_tasks() -> Range {
        range(vec![commit('1', '0', "one"), commit('2', '1', "two")])
    }

    #[test]
    fn a_range_of_the_phases_own_commits_is_trusted() {
        let tasks = [task("one"), task("two"), verification("check")];

        assert!(two_tasks().is_trusted(BaseOrigin::Recorded, &tasks));
        assert!(two_tasks().is_trusted(BaseOrigin::Derived, &tasks));
    }

    #[test]
    fn a_base_that_is_no_ancestor_makes_a_range_untrusted() {
        let stale = Range {
            base_is_ancestor: false,
            ..two_tasks()
        };

        for origin in [BaseOrigin::Recorded, BaseOrigin::Derived] {
            assert!(!stale.is_trusted(origin, &[task("one"), task("two")]));
        }
    }

    #[test]
    fn an_empty_range_is_not_trusted() {
        for origin in [BaseOrigin::Recorded, BaseOrigin::Derived] {
            assert!(!range(Vec::new()).is_trusted(origin, &[verification("check")]));
        }
    }

    #[test]
    fn a_commit_of_a_foreign_subject_makes_a_range_untrusted() {
        for origin in [BaseOrigin::Recorded, BaseOrigin::Derived] {
            assert!(!two_tasks().is_trusted(origin, &[task("one")]));
        }
    }

    #[test]
    fn a_derived_base_asks_for_every_finished_implementation() {
        let tasks = [task("one"), task("two"), task("three")];

        assert!(two_tasks().is_trusted(BaseOrigin::Recorded, &tasks));
        assert!(!two_tasks().is_trusted(BaseOrigin::Derived, &tasks));

        let without_message = RecordedTask {
            message: None,
            ..task("three")
        };
        let tasks = [task("one"), task("two"), without_message];
        assert!(!two_tasks().is_trusted(BaseOrigin::Derived, &tasks));
    }

    #[test]
    fn a_tasks_commit_is_the_one_with_its_subject() {
        let range = two_tasks();
        let recorded_elsewhere = RecordedTask {
            commit: Some(id('9')),
            ..task("two")
        };

        let found = range.commit_of(&recorded_elsewhere).expect("a commit");
        assert_eq!(found.id, id('2'));
        assert_eq!(range.commit_of(&task("three")), None);
    }

    #[test]
    fn the_recorded_id_counts_where_the_subject_does_not_tell() {
        let twice = range(vec![commit('1', '0', "one"), commit('2', '1', "one")]);
        let recorded = |digit| RecordedTask {
            commit: Some(id(digit)),
            ..task("one")
        };

        assert_eq!(twice.commit_of(&task("one")), None);
        let second = recorded('2');
        let found = twice.commit_of(&second).expect("a commit");
        assert_eq!(found.id, id('2'));

        let renamed = RecordedTask {
            message: Some("reworded".to_owned()),
            ..recorded('1')
        };
        let found = twice.commit_of(&renamed).expect("a commit");
        assert_eq!(found.id, id('1'));
    }

    #[test]
    fn an_old_id_outside_the_range_is_no_commit_of_the_task() {
        let old = RecordedTask {
            commit: Some(id('9')),
            ..task("three")
        };

        assert_eq!(two_tasks().commit_of(&old), None);
    }

    #[test]
    fn a_tasks_recorded_base_has_to_be_the_parent_of_its_commit() {
        let range = two_tasks();
        let on = |digit| RecordedTask {
            base: Some(id(digit)),
            ..task("two")
        };

        assert!(range.commit_of(&on('1')).is_some());
        assert_eq!(range.commit_of(&on('0')), None);
    }

    #[test]
    fn a_reason_is_written_as_one_word() {
        let reasons = [
            NotRecorded::BaseDoesNotFit,
            NotRecorded::BaseNotRecorded,
            NotRecorded::CommitNotFound,
            NotRecorded::NothingKnown,
        ];

        assert_eq!(
            serde_json::to_value(reasons).expect("serialises"),
            json!([
                "baseDoesNotFit",
                "baseNotRecorded",
                "commitNotFound",
                "nothingKnown"
            ])
        );
    }
}
