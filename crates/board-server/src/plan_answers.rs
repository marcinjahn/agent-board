//! What GitHub said of the pull requests and commits that the plans of initiatives name.
//!
//! It is kept in memory only, so after a start nothing is known until it is read. Its lock is held
//! for work in memory alone and is taken inside no other but the board-write lock.

use std::mem;
use std::sync::{Mutex, MutexGuard, PoisonError};

use board_core::commit_address::CommitAddress;
use board_core::initiative::{
    self, GithubAddresses, GithubAnswers, PullRequestAnswer, PullRequestState,
};
use board_core::pull_request::PullRequest;

use crate::github::{Checks, NotRead, PrState, PullRequestReading};

/// How many addresses that only plans name are asked about in one round.
const ASKED_PER_ROUND: usize = 30;

/// Something GitHub is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Address {
    PullRequest(PullRequest),
    Commit(CommitAddress),
}

impl Address {
    pub fn url(&self) -> String {
        match self {
            Self::PullRequest(address) => address.url(),
            Self::Commit(address) => address.url(),
        }
    }
}

/// What the plans need to know of GitHub, each address once.
#[derive(Default)]
pub(crate) struct Needs {
    pub addresses: Vec<Address>,
    /// The pull requests whose checks are needed too, and not only their state.
    pub checked: Vec<PullRequest>,
}

impl Needs {
    /// Adds what one plan needs.
    pub fn add(&mut self, plan: GithubAddresses) {
        let pull_requests = plan.pull_requests.into_iter().map(Address::PullRequest);
        let commits = plan.commits.into_iter().map(Address::Commit);
        for address in pull_requests.chain(commits) {
            if !self.addresses.contains(&address) {
                self.addresses.push(address);
            }
        }
        for address in plan.checked_pull_requests {
            if !self.checked.contains(&address) {
                self.checked.push(address);
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct PlanAnswers(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    /// Holds answers for the needed addresses only.
    answers: GithubAnswers,
    needed: Vec<Needed>,
    /// The needed pull requests whose checks are needed too.
    checked: Vec<PullRequest>,
    /// The number of the round that began last.
    round: u64,
}

/// An address that a plan needs.
struct Needed {
    address: Address,
    /// The round in which it was last asked about.
    asked: Option<u64>,
}

impl PlanAnswers {
    /// Begins a round in which the plans need `needs`, and forgets all other addresses. Returns
    /// those to ask about beside the pull requests `read_anyway`: never one whose answer is final,
    /// and of too many those whose last question is the longest ago, so that each has its turn.
    pub fn begin_round(&self, needs: Needs, read_anyway: &[PullRequest]) -> Vec<Address> {
        let mut kept = self.lock();
        kept.round += 1;
        kept.need_only(needs.addresses);
        kept.checked = needs.checked;
        let mut due: Vec<&Needed> = kept
            .needed
            .iter()
            .filter(|needed| match &needed.address {
                Address::PullRequest(address) => {
                    !read_anyway.contains(address) && !kept.is_final(&needed.address)
                }
                Address::Commit(_) => !kept.is_final(&needed.address),
            })
            .collect();
        // Never asked sorts first.
        due.sort_by_key(|needed| needed.asked);
        due.into_iter()
            .take(ASKED_PER_ROUND)
            .map(|needed| needed.address.clone())
            .collect()
    }

    /// Notes what was read of a pull request, `None` if it could not be. One that no plan needs is
    /// not kept.
    pub fn note_pull_request(&self, address: &PullRequest, reading: Option<PullRequestReading>) {
        let mut kept = self.lock();
        if kept.takes(&Address::PullRequest(address.clone()), reading.is_some()) {
            let answer = reading.map(pull_request_answer);
            kept.answers.set_pull_request(address, answer);
        }
    }

    /// As [`note_pull_request`](Self::note_pull_request) for the checks of a commit, of which a
    /// reading may find none.
    pub fn note_commit(&self, address: &CommitAddress, reading: Result<Option<Checks>, NotRead>) {
        let mut kept = self.lock();
        if kept.takes(&Address::Commit(address.clone()), reading.is_ok()) {
            kept.answers
                .set_commit(address, reading.ok().map(told_checks));
        }
    }

    /// Every answer known now.
    pub fn known(&self) -> GithubAnswers {
        self.lock().answers.clone()
    }

    /// Nothing that can panic runs while the lock is held with an entry half changed.
    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Kept {
    fn need_only(&mut self, needed: Vec<Address>) {
        let before = mem::take(&mut self.needed);
        for old in before.iter().filter(|old| !needed.contains(&old.address)) {
            match &old.address {
                Address::PullRequest(address) => self.answers.set_pull_request(address, None),
                Address::Commit(address) => self.answers.set_commit(address, None),
            }
        }
        self.needed = needed
            .into_iter()
            .map(|address| {
                let known = before.iter().find(|old| old.address == address);
                let asked = known.and_then(|old| old.asked);
                Needed { address, asked }
            })
            .collect();
    }

    /// Notes that the address was asked about in this round, and says whether the outcome is to be
    /// kept: only for a needed address, and a failure not in place of a final answer.
    fn takes(&mut self, address: &Address, is_read: bool) -> bool {
        let round = self.round;
        let Some(needed) = self
            .needed
            .iter_mut()
            .find(|needed| needed.address == *address)
        else {
            return false;
        };
        needed.asked = Some(round);
        is_read || !self.is_final(address)
    }

    /// Whether what is known of the address, as far as a plan needs it, will not change. Failed
    /// checks may be run again on the same commit, so they are not final. The checks of a pull
    /// request may go on after it was merged; one without any by then is taken to have none.
    fn is_final(&self, address: &Address) -> bool {
        match address {
            Address::PullRequest(address) => {
                self.answers.pull_request(address).is_some_and(|answer| {
                    answer.state != PullRequestState::Open
                        && (!self.checked.contains(address)
                            || matches!(
                                answer.checks,
                                initiative::Checks::Passing | initiative::Checks::NoneReported
                            ))
                })
            }
            Address::Commit(address) => {
                self.answers.commit(address) == Some(initiative::Checks::Passing)
            }
        }
    }
}

fn pull_request_answer(reading: PullRequestReading) -> PullRequestAnswer {
    PullRequestAnswer {
        state: match reading.state {
            PrState::Merged => PullRequestState::Merged,
            PrState::Closed => PullRequestState::Closed,
            PrState::Open | PrState::Draft | PrState::Approved | PrState::ChangesRequested => {
                PullRequestState::Open
            }
        },
        checks: told_checks(reading.checks),
        head: reading.head,
    }
}

const fn told_checks(checks: Option<Checks>) -> initiative::Checks {
    match checks {
        Some(Checks::Passing) => initiative::Checks::Passing,
        Some(Checks::Running) => initiative::Checks::Running,
        Some(Checks::Failing) => initiative::Checks::Failing,
        None => initiative::Checks::NoneReported,
    }
}

#[cfg(test)]
mod tests {
    use board_core::task_changes::CommitId;

    use super::*;

    fn pull_request(number: usize) -> PullRequest {
        let url = format!("https://github.com/example-owner/example-repo/pull/{number}");
        PullRequest::from_url(&url).unwrap()
    }

    fn commit(number: usize) -> CommitAddress {
        let url = format!("https://github.com/example-owner/example-repo/commit/{number:040}");
        CommitAddress::from_url(&url).unwrap()
    }

    fn reading(state: PrState) -> PullRequestReading {
        PullRequestReading {
            state,
            checks: None,
            head: None,
            review_decision: None,
            title: None,
        }
    }

    /// Begins a round in which only the state of the pull requests is needed.
    fn begin_round(
        answers: &PlanAnswers,
        addresses: Vec<Address>,
        read_anyway: &[PullRequest],
    ) -> Vec<Address> {
        let needs = Needs {
            addresses,
            checked: Vec::new(),
        };
        answers.begin_round(needs, read_anyway)
    }

    fn known_commit(answers: &PlanAnswers, address: &CommitAddress) -> Option<initiative::Checks> {
        answers.lock().answers.commit(address)
    }

    fn known_state(answers: &PlanAnswers, address: &PullRequest) -> Option<PullRequestState> {
        let answer = answers.lock().answers.pull_request(address);
        answer.map(|answer| answer.state)
    }

    #[test]
    fn a_commit_is_asked_about_until_its_checks_have_passed() {
        let answers = PlanAnswers::default();
        let address = commit(1);
        let begin = || begin_round(&answers, vec![Address::Commit(address.clone())], &[]);

        for (reading, told) in [
            (Err(NotRead::TimedOut), None),
            (Ok(None), Some(initiative::Checks::NoneReported)),
            (Ok(Some(Checks::Running)), Some(initiative::Checks::Running)),
            (Ok(Some(Checks::Failing)), Some(initiative::Checks::Failing)),
            (Ok(Some(Checks::Passing)), Some(initiative::Checks::Passing)),
        ] {
            assert_eq!(begin(), [Address::Commit(address.clone())], "{reading:?}");
            answers.note_commit(&address, reading);
            assert_eq!(known_commit(&answers, &address), told);
        }
        assert_eq!(begin(), []);
    }

    #[test]
    fn a_pull_request_is_asked_about_while_it_is_open() {
        for (state, told) in [
            (PrState::Open, PullRequestState::Open),
            (PrState::Draft, PullRequestState::Open),
            (PrState::Approved, PullRequestState::Open),
            (PrState::ChangesRequested, PullRequestState::Open),
            (PrState::Merged, PullRequestState::Merged),
            (PrState::Closed, PullRequestState::Closed),
        ] {
            let answers = PlanAnswers::default();
            let address = pull_request(1);
            let begin = || begin_round(&answers, vec![Address::PullRequest(address.clone())], &[]);
            begin();

            answers.note_pull_request(&address, Some(reading(state)));

            assert_eq!(known_state(&answers, &address), Some(told));
            let is_open = told == PullRequestState::Open;
            assert_eq!(begin().len(), usize::from(is_open), "{state:?}");
        }
    }

    #[test]
    fn the_head_of_a_pull_request_is_known_from_its_last_reading() {
        let answers = PlanAnswers::default();
        let address = pull_request(1);
        begin_round(&answers, vec![Address::PullRequest(address.clone())], &[]);

        for head in [CommitId::from_text(&"a".repeat(40)), None] {
            let read = PullRequestReading {
                head: head.clone(),
                ..reading(PrState::Open)
            };
            answers.note_pull_request(&address, Some(read));

            let known = answers.known().pull_request(&address).unwrap();
            assert_eq!(known.head, head);
        }
    }

    #[test]
    fn a_finished_pull_request_whose_checks_are_needed_is_asked_about_until_they_are_green() {
        for state in [PrState::Merged, PrState::Closed] {
            for (checks, is_final) in [
                (Some(Checks::Running), false),
                (Some(Checks::Failing), false),
                (Some(Checks::Passing), true),
                (None, true),
            ] {
                let answers = PlanAnswers::default();
                let address = pull_request(1);
                let begin = |checked: &[PullRequest]| {
                    let needs = Needs {
                        addresses: vec![Address::PullRequest(address.clone())],
                        checked: checked.to_vec(),
                    };
                    answers.begin_round(needs, &[]).len()
                };
                let checked = std::slice::from_ref(&address);
                begin(checked);

                let read = PullRequestReading {
                    checks,
                    ..reading(state)
                };
                answers.note_pull_request(&address, Some(read));

                let asked = usize::from(!is_final);
                assert_eq!(begin(checked), asked, "{state:?} {checks:?}");
                assert_eq!(begin(&[]), 0, "{state:?} {checks:?}");
                assert_eq!(begin(checked), asked, "{state:?} {checks:?}");

                answers.note_pull_request(&address, None);
                assert_eq!(known_state(&answers, &address).is_some(), is_final);
            }
        }
    }

    #[test]
    fn a_failed_reading_takes_back_only_an_answer_that_is_not_final() {
        let answers = PlanAnswers::default();
        let (failed, passed) = (commit(1), commit(2));
        let (open, merged) = (pull_request(1), pull_request(2));
        begin_round(
            &answers,
            vec![
                Address::Commit(failed.clone()),
                Address::Commit(passed.clone()),
                Address::PullRequest(open.clone()),
                Address::PullRequest(merged.clone()),
            ],
            &[],
        );
        answers.note_commit(&failed, Ok(Some(Checks::Failing)));
        answers.note_commit(&passed, Ok(Some(Checks::Passing)));
        answers.note_pull_request(&open, Some(reading(PrState::Open)));
        answers.note_pull_request(&merged, Some(reading(PrState::Merged)));

        for address in [&failed, &passed] {
            answers.note_commit(address, Err(NotRead::TimedOut));
        }
        for address in [&open, &merged] {
            answers.note_pull_request(address, None);
        }

        assert_eq!(known_commit(&answers, &failed), None);
        assert_eq!(
            known_commit(&answers, &passed),
            Some(initiative::Checks::Passing)
        );
        assert_eq!(known_state(&answers, &open), None);
        assert_eq!(
            known_state(&answers, &merged),
            Some(PullRequestState::Merged)
        );
    }

    #[test]
    fn an_address_that_no_plan_needs_is_forgotten() {
        let answers = PlanAnswers::default();
        let address = commit(1);
        let needed = || vec![Address::Commit(address.clone())];
        begin_round(&answers, needed(), &[]);
        answers.note_commit(&address, Ok(Some(Checks::Passing)));
        assert_eq!(begin_round(&answers, needed(), &[]), []);

        assert_eq!(begin_round(&answers, Vec::new(), &[]), []);
        assert_eq!(known_commit(&answers, &address), None);
        answers.note_commit(&address, Ok(Some(Checks::Passing)));
        assert_eq!(known_commit(&answers, &address), None);

        assert_eq!(begin_round(&answers, needed(), &[]), needed());
    }

    #[test]
    fn a_pull_request_that_is_read_anyway_is_not_asked_about_again() {
        let answers = PlanAnswers::default();
        let address = pull_request(1);
        let needed = vec![Address::PullRequest(address.clone())];

        assert_eq!(
            begin_round(&answers, needed, std::slice::from_ref(&address)),
            []
        );

        answers.note_pull_request(&address, Some(reading(PrState::Open)));
        assert_eq!(
            known_state(&answers, &address),
            Some(PullRequestState::Open)
        );
    }

    #[test]
    fn addresses_that_cannot_be_read_do_not_keep_the_others_from_their_turn() {
        let answers = PlanAnswers::default();
        let addresses: Vec<_> = (0..2 * ASKED_PER_ROUND).map(commit).collect();
        let needed = || addresses.iter().cloned().map(Address::Commit).collect();
        let (unreadable, others) = addresses.split_at(ASKED_PER_ROUND);
        let as_asked = |commits: &[CommitAddress]| -> Vec<_> {
            commits.iter().cloned().map(Address::Commit).collect()
        };

        for _ in 0..2 {
            assert_eq!(begin_round(&answers, needed(), &[]), as_asked(unreadable));
            for address in unreadable {
                answers.note_commit(address, Err(NotRead::TimedOut));
            }
            assert_eq!(begin_round(&answers, needed(), &[]), as_asked(others));
            for address in others {
                answers.note_commit(address, Ok(Some(Checks::Running)));
            }
        }
    }
}
