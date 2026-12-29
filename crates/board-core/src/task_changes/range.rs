//! Which commits between a base and a head are a phase's, and which of them is a task's.

use serde::Serialize;

use super::{BranchName, CommitId};
use crate::commit_address::CommitAddress;

/// What a plan records of a phase that its changes are found with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordedPhase {
    /// The absolute path of its repository.
    pub repository: Option<String>,
    pub base: Option<CommitId>,
    /// The branch that it was pushed to.
    pub branch: Option<BranchName>,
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
    #[error("the subject of the task does not tell which commit is its own")]
    CommitAmbiguous,
    #[error("no commit of the task is found")]
    CommitNotFound,
    #[error("no workspace and no commit are known")]
    NothingKnown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: CommitId,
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

    fn with_subject_of<'a>(&'a self, task: &RecordedTask) -> impl Iterator<Item = &'a Commit> {
        self.commits
            .iter()
            .filter(move |commit| task.message.as_deref() == Some(commit.subject.as_str()))
    }

    /// Whether this range, which ends at a rewritten head, holds all of the work of the one that
    /// ends at the earlier head. Where that one cannot be told, all of the finished work has to be
    /// here.
    #[must_use]
    pub fn takes_over(&self, earlier: Option<&Self>, tasks: &[RecordedTask]) -> bool {
        match earlier {
            Some(earlier) => earlier.commits.iter().all(|old| {
                self.commits
                    .iter()
                    .any(|commit| commit.subject == old.subject)
            }),
            None => self.holds_the_finished_work(tasks),
        }
    }

    /// The commit of `task`, one of `tasks`, which are all of the phase: the only one with its
    /// subject, if no other task has that subject, else the recorded one if it is in the range,
    /// since an id recorded before a rewrite names an old version.
    ///
    /// # Errors
    ///
    /// [`NotRecorded`] when neither tells a commit.
    pub fn commit_of(
        &self,
        task: &RecordedTask,
        tasks: &[RecordedTask],
    ) -> Result<&Commit, NotRecorded> {
        let is_shared = tasks
            .iter()
            .filter(|other| other.message == task.message)
            .count()
            > 1;
        let mut named = self.with_subject_of(task);
        let (first, second) = (named.next(), named.next());
        if let (Some(only), None, false) = (first, second, is_shared) {
            return Ok(only);
        }
        task.commit
            .as_ref()
            .and_then(|recorded| self.commits.iter().find(|commit| commit.id == *recorded))
            .ok_or(if first.is_some() {
                NotRecorded::CommitAmbiguous
            } else {
                NotRecorded::CommitNotFound
            })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn id(digit: char) -> CommitId {
        CommitId::from_text(&digit.to_string().repeat(40)).expect("an id")
    }

    fn commit(digit: char, subject: &str) -> Commit {
        Commit {
            id: id(digit),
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
        range(vec![commit('1', "one"), commit('2', "two")])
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

    /// The commit of `task` where the phase has these tasks and no other.
    fn found(range: &Range, task: &RecordedTask) -> Result<CommitId, NotRecorded> {
        let commit = range.commit_of(task, std::slice::from_ref(task));
        commit.map(|commit| commit.id.clone())
    }

    #[test]
    fn a_tasks_commit_is_the_one_with_its_subject() {
        let range = two_tasks();
        let recorded_elsewhere = RecordedTask {
            commit: Some(id('9')),
            ..task("two")
        };

        assert_eq!(found(&range, &recorded_elsewhere), Ok(id('2')));
        assert_eq!(
            found(&range, &task("three")),
            Err(NotRecorded::CommitNotFound)
        );
    }

    #[test]
    fn the_recorded_id_counts_where_the_subject_does_not_tell() {
        let twice = range(vec![commit('1', "one"), commit('2', "one")]);
        let recorded = |digit| RecordedTask {
            commit: Some(id(digit)),
            ..task("one")
        };

        assert_eq!(
            found(&twice, &task("one")),
            Err(NotRecorded::CommitAmbiguous)
        );
        assert_eq!(found(&twice, &recorded('2')), Ok(id('2')));
        assert_eq!(
            found(&twice, &recorded('9')),
            Err(NotRecorded::CommitAmbiguous)
        );

        let renamed = RecordedTask {
            message: Some("reworded".to_owned()),
            ..recorded('1')
        };
        assert_eq!(found(&twice, &renamed), Ok(id('1')));
    }

    #[test]
    fn a_subject_that_two_tasks_have_tells_neither_of_them_its_commit() {
        let range = two_tasks();
        let other = RecordedTask {
            id: "other".to_owned(),
            ..task("one")
        };
        let tasks = [task("one"), other];

        assert_eq!(
            range.commit_of(&tasks[0], &tasks),
            Err(NotRecorded::CommitAmbiguous)
        );
        let recorded = RecordedTask {
            commit: Some(id('1')),
            ..task("one")
        };
        let tasks = [recorded, tasks[1].clone()];
        assert_eq!(
            range.commit_of(&tasks[0], &tasks).map(|commit| &commit.id),
            Ok(&id('1'))
        );
    }

    #[test]
    fn an_old_id_outside_the_range_is_no_commit_of_the_task() {
        let old = RecordedTask {
            commit: Some(id('9')),
            ..task("three")
        };

        assert_eq!(found(&two_tasks(), &old), Err(NotRecorded::CommitNotFound));
    }

    #[test]
    fn a_range_takes_over_from_an_earlier_one_whose_every_subject_it_has() {
        let earlier = two_tasks();
        let rewritten = range(vec![
            commit('3', "zero"),
            commit('4', "two"),
            commit('5', "one"),
        ]);
        let tasks = [task("one"), task("two"), task("three")];

        assert!(rewritten.takes_over(Some(&earlier), &tasks));
        assert!(!earlier.takes_over(Some(&rewritten), &tasks));
    }

    #[test]
    fn without_an_earlier_range_every_finished_implementation_has_to_be_there() {
        let tasks = [task("one"), task("two"), verification("check")];
        assert!(two_tasks().takes_over(None, &tasks));

        let tasks = [task("one"), task("two"), task("three")];
        assert!(!two_tasks().takes_over(None, &tasks));
    }

    #[test]
    fn a_reason_is_written_as_one_word() {
        let reasons = [
            NotRecorded::BaseDoesNotFit,
            NotRecorded::BaseNotRecorded,
            NotRecorded::CommitAmbiguous,
            NotRecorded::CommitNotFound,
            NotRecorded::NothingKnown,
        ];

        assert_eq!(
            serde_json::to_value(reasons).expect("serialises"),
            json!([
                "baseDoesNotFit",
                "baseNotRecorded",
                "commitAmbiguous",
                "commitNotFound",
                "nothingKnown"
            ])
        );
    }
}
