//! Which workflow runs belong to an entry.
//!
//! 1. Of the runs of the merge commit, those a push started. While the commit is the tip of its
//!    branch it carries runs of schedules and issues too, which are no part of a deployment.
//! 2. Those the hub attached.
//! 3. For a run that was cancelled before it started, the next one of its workflow on the base
//!    branch whose commit contains the merge commit.
//! 4. For a workflow of the repository's templates that has no run by then, its first run after the
//!    merge that another run, a release or a person started and whose commit contains the merge
//!    commit. This one is a guess, as GitHub does not say what started a run.
//!
//! An entry that is itself a workflow run has that run only.

use super::facts::Repository;
use super::reading::{AttachedBy, EntryReading, FoundRun, Questions, RunKey, RunReading};
use super::template::RunTemplate;

const PUSH: &str = "push";

/// The events that start a run of which only the template tells that it is part of a deployment.
const GUESSED_EVENTS: [&str; 5] = [
    "workflow_run",
    "workflow_dispatch",
    "repository_dispatch",
    "release",
    "deployment",
];

/// An entry whose runs are looked for.
#[derive(Clone, Copy)]
pub(super) struct Subject<'a> {
    pub reading: &'a EntryReading,
    /// The entry's own run, for one that is a run.
    pub own_run: Option<&'a RunKey>,
    /// The runs the hub wrote.
    pub hub_runs: &'a [RunKey],
    pub is_finished: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Found {
    pub runs: Vec<FoundRun>,
    pub questions: Questions,
    pub is_ambiguous: bool,
}

impl Found {
    fn has(&self, key: &RunKey) -> bool {
        self.runs.iter().any(|run| run.key == *key)
    }

    fn add(&mut self, key: &RunKey, attached_by: AttachedBy) {
        if !self.has(key) {
            self.runs.push(FoundRun {
                key: key.clone(),
                attached_by: Some(attached_by),
            });
        }
    }

    fn ask(&mut self, commit: &str) {
        if !self.questions.contains.iter().any(|known| known == commit) {
            self.questions.contains.push(commit.to_owned());
        }
    }
}

/// The runs of a workflow that a guess can choose from, the first of them being the guess.
struct Guess<'a> {
    workflow: u64,
    fitting: Vec<&'a RunReading>,
    /// The commit that has to be asked about before a later run can be chosen.
    unknown: Option<&'a str>,
}

/// The runs of each entry, in the order of `subjects`. They are looked for together, because a
/// guess that fits two entries is not given to one of them. What a finished entry has is not looked
/// for again and only counts for the others.
pub(super) fn belonging(
    subjects: &[Subject<'_>],
    runs: &[RunReading],
    templates: &[RunTemplate],
) -> Vec<Option<Found>> {
    let mut found: Vec<(Option<Found>, Vec<Guess<'_>>)> = subjects
        .iter()
        .map(|subject| {
            if subject.is_finished {
                return (None, Vec::new());
            }
            let mut found = certain(*subject, runs);
            let guesses = guesses(*subject, subjects, &found, runs, templates);
            if subject.own_run.is_none() {
                replace_cancelled(*subject, &mut found, runs);
            }
            (Some(found), guesses)
        })
        .collect();
    let choices: Vec<Vec<RunKey>> = subjects
        .iter()
        .zip(&found)
        .map(|(subject, (_, guesses))| chosen(*subject, guesses))
        .collect();
    for (index, (found, guesses)) in found.iter_mut().enumerate() {
        let Some(found) = found else { continue };
        for guess in guesses {
            let rivals = guess.fitting.first().map_or(0, |first| {
                choices
                    .iter()
                    .enumerate()
                    .filter(|(other, keys)| *other != index && keys.contains(&first.key))
                    .count()
            });
            take_guess(found, guess, rivals);
        }
    }
    found.into_iter().map(|(found, _)| found).collect()
}

/// The runs an entry has by guess.
fn chosen(subject: Subject<'_>, guesses: &[Guess<'_>]) -> Vec<RunKey> {
    let kept = subject
        .reading
        .runs
        .iter()
        .filter(|run| subject.is_finished && run.attached_by == Some(AttachedBy::Guess))
        .map(|run| run.key.clone());
    let first = guesses
        .iter()
        .filter_map(|guess| guess.fitting.first())
        .map(|run| run.key.clone());
    kept.chain(first).collect()
}

/// The runs of which it is known that they belong.
fn certain(subject: Subject<'_>, runs: &[RunReading]) -> Found {
    let mut found = Found::default();
    if let Some(key) = subject.own_run {
        found.runs.push(FoundRun {
            key: key.clone(),
            attached_by: None,
        });
        return found;
    }
    if let Some(merge) = subject.reading.merge() {
        for run in in_order(runs, &subject.reading.repository) {
            if run.event == PUSH && run.commit == merge.commit {
                found.add(&run.key, AttachedBy::Commit);
            }
        }
    }
    for key in subject.hub_runs {
        found.add(key, AttachedBy::Hub);
    }
    found
}

/// Follows each run that was cancelled before it started to the one that took its place.
fn replace_cancelled(subject: Subject<'_>, found: &mut Found, runs: &[RunReading]) {
    let cancelled: Vec<&RunReading> = runs
        .iter()
        .filter(|run| found.has(&run.key) && run.never_started())
        .collect();
    for run in cancelled {
        follow_replacements(subject, found, run, runs);
    }
}

/// Adds the replacement of `cancelled`, and that of the replacement if it was cancelled as well.
fn follow_replacements(
    subject: Subject<'_>,
    found: &mut Found,
    cancelled: &RunReading,
    runs: &[RunReading],
) {
    let reading = subject.reading;
    let Some(pull) = reading.pull.as_ref().filter(|pull| pull.merge.is_some()) else {
        return;
    };
    if cancelled.key.repository != reading.repository {
        return;
    }
    let later = in_order(runs, &reading.repository).filter(|run| {
        run.workflow == cancelled.workflow
            && (run.created_at, run.key.id) > (cancelled.created_at, cancelled.key.id)
            && run.branch.as_deref() == Some(pull.base.as_str())
            && is_deploying_event(&run.event)
    });
    for run in later {
        match reading.is_in(&run.commit) {
            Some(false) => {}
            Some(true) => {
                found.add(&run.key, AttachedBy::Replacement);
                if !run.never_started() {
                    return;
                }
            }
            None => {
                found.ask(&run.commit);
                return;
            }
        }
    }
    look_for(found, cancelled.workflow);
}

fn look_for(found: &mut Found, workflow: u64) {
    if !found.questions.next_runs.contains(&workflow) {
        found.questions.next_runs.push(workflow);
    }
}

pub(super) fn is_deploying_event(event: &str) -> bool {
    event == PUSH || GUESSED_EVENTS.contains(&event)
}

/// What each workflow of the templates without a run of its own can choose from.
fn guesses<'a>(
    subject: Subject<'a>,
    subjects: &[Subject<'_>],
    found: &Found,
    runs: &'a [RunReading],
    templates: &[RunTemplate],
) -> Vec<Guess<'a>> {
    let reading = subject.reading;
    if subject.own_run.is_some() || reading.merge().is_none() {
        return Vec::new();
    }
    templates
        .iter()
        .filter(|template| template.repository == reading.repository)
        .filter(|template| {
            !runs
                .iter()
                .any(|run| template.is_of(run) && found.has(&run.key))
        })
        .map(|template| fitting(subject, subjects, template.workflow, runs))
        .collect()
}

fn fitting<'a>(
    subject: Subject<'a>,
    subjects: &[Subject<'_>],
    workflow: u64,
    runs: &'a [RunReading],
) -> Guess<'a> {
    let reading = subject.reading;
    let mut guess = Guess {
        workflow,
        fitting: Vec::new(),
        unknown: None,
    };
    let candidates = in_order(runs, &reading.repository).filter(|run| {
        run.workflow == workflow
            && GUESSED_EVENTS.contains(&run.event.as_str())
            && reading
                .merge()
                .is_some_and(|merge| run.created_at >= merge.at)
            // The hub said whose it is.
            && !subjects
                .iter()
                .any(|other| other.hub_runs.contains(&run.key))
            && !run.never_started()
    });
    for run in candidates {
        match reading.is_in(&run.commit) {
            Some(true) => guess.fitting.push(run),
            Some(false) => {}
            None => {
                guess.unknown = Some(&run.commit);
                break;
            }
        }
    }
    guess
}

/// Gives an entry its guess. When other entries have the same one, the runs cannot be told apart:
/// each entry gets as many of them as there are entries, and says so.
fn take_guess(found: &mut Found, guess: &Guess<'_>, rivals: usize) {
    let wanted = rivals + 1;
    for run in guess.fitting.iter().take(wanted) {
        found.add(&run.key, AttachedBy::Guess);
    }
    found.is_ambiguous |= rivals > 0;
    if guess.fitting.len() < wanted {
        match guess.unknown {
            Some(commit) => found.ask(commit),
            None => look_for(found, guess.workflow),
        }
    }
}

/// The runs of a repository, the oldest first.
fn in_order<'a>(
    runs: &'a [RunReading],
    repository: &Repository,
) -> impl Iterator<Item = &'a RunReading> {
    let mut runs: Vec<&RunReading> = runs
        .iter()
        .filter(|run| run.key.repository == *repository)
        .collect();
    runs.sort_by_key(|run| (run.created_at, run.key.id));
    runs.into_iter()
}

#[cfg(test)]
mod tests {
    use super::super::facts::RunFacts;
    use super::super::test_support::{
        LATER, MERGE, OTHER, at, job, merged, reading_of, repository, run,
    };
    use super::*;

    const BUILD: u64 = 10;
    const DEPLOY: u64 = 20;

    fn known(facts: RunFacts) -> RunReading {
        RunReading::new(&repository(), facts)
    }

    fn started(id: u64, workflow: u64, event: &str, commit: &str) -> RunReading {
        known(run(id, workflow, event, commit, "in_progress", None))
    }

    fn cancelled(id: u64, commit: &str, has_run: bool) -> RunReading {
        let mut run = known(run(
            id,
            BUILD,
            "push",
            commit,
            "completed",
            Some("cancelled"),
        ));
        let conclusion = if has_run { "success" } else { "cancelled" };
        run.set_jobs(vec![job(
            1,
            "Build",
            "completed",
            Some(conclusion),
            None,
            None,
        )]);
        run
    }

    fn template(workflow: u64) -> RunTemplate {
        RunTemplate {
            repository: repository(),
            workflow,
            jobs: Vec::new(),
            used_at: at(0),
        }
    }

    fn entry(commit: &str) -> EntryReading {
        let mut reading = reading_of(42);
        reading.pull = Some(merged(commit, 0));
        reading
    }

    fn subject(reading: &EntryReading) -> Subject<'_> {
        Subject {
            reading,
            own_run: None,
            hub_runs: &[],
            is_finished: false,
        }
    }

    fn key(id: u64) -> RunKey {
        RunKey {
            repository: repository(),
            id,
        }
    }

    fn one(subject: Subject<'_>, runs: &[RunReading], templates: &[RunTemplate]) -> Found {
        belonging(&[subject], runs, templates).remove(0).unwrap()
    }

    fn told(found: &Found) -> Vec<(u64, AttachedBy)> {
        found
            .runs
            .iter()
            .map(|run| (run.key.id, run.attached_by.unwrap()))
            .collect()
    }

    #[test]
    fn a_run_of_the_merge_commit_belongs_by_its_event() {
        let reading = entry(MERGE);
        for (event, without_template, with_template) in [
            ("push", Some(AttachedBy::Commit), Some(AttachedBy::Commit)),
            ("workflow_run", None, Some(AttachedBy::Guess)),
            ("workflow_dispatch", None, Some(AttachedBy::Guess)),
            ("repository_dispatch", None, Some(AttachedBy::Guess)),
            ("release", None, Some(AttachedBy::Guess)),
            ("deployment", None, Some(AttachedBy::Guess)),
            ("schedule", None, None),
            ("issues", None, None),
            ("pull_request", None, None),
            ("a_new_event", None, None),
        ] {
            let runs = [started(1, DEPLOY, event, MERGE)];
            for (templates, by) in [
                (vec![], without_template),
                (vec![template(DEPLOY)], with_template),
            ] {
                let expected: Vec<_> = by.map(|by| (1, by)).into_iter().collect();
                assert_eq!(
                    told(&one(subject(&reading), &runs, &templates)),
                    expected,
                    "{event}"
                );
            }
            let hub_runs = [key(1)];
            let attached = Subject {
                hub_runs: &hub_runs,
                ..subject(&reading)
            };
            assert_eq!(one(attached, &runs, &[]).runs.len(), 1, "{event}");
        }
    }

    #[test]
    fn a_run_of_another_commit_or_repository_belongs_to_nobody() {
        let reading = entry(MERGE);
        let mut elsewhere = started(2, BUILD, "push", MERGE);
        elsewhere.key.repository.name = "depot".to_owned();
        let runs = [started(1, BUILD, "push", LATER), elsewhere];
        assert_eq!(one(subject(&reading), &runs, &[]), Found::default());
        let unmerged = reading_of(42);
        let runs = [started(1, BUILD, "push", MERGE)];
        assert_eq!(
            one(subject(&unmerged), &runs, &[template(DEPLOY)]),
            Found::default()
        );
    }

    #[test]
    fn a_run_the_hub_attached_belongs_also_before_it_was_read() {
        let reading = reading_of(42);
        let hub_runs = [key(9)];
        let found = one(
            Subject {
                hub_runs: &hub_runs,
                ..subject(&reading)
            },
            &[],
            &[],
        );
        assert_eq!(told(&found), [(9, AttachedBy::Hub)]);
    }

    #[test]
    fn an_entry_that_is_a_run_has_that_run_only() {
        let reading = entry(MERGE);
        let (own, hub_runs) = (key(9), [key(8)]);
        let runs = [
            started(7, BUILD, "push", MERGE),
            cancelled(9, MERGE, false),
            started(10, BUILD, "push", LATER),
        ];
        let found = one(
            Subject {
                own_run: Some(&own),
                hub_runs: &hub_runs,
                ..subject(&reading)
            },
            &runs,
            &[template(DEPLOY)],
        );
        let expected = Found {
            runs: vec![FoundRun {
                key: own.clone(),
                attached_by: None,
            }],
            ..Found::default()
        };
        assert_eq!(found, expected);
    }

    #[test]
    fn a_run_that_was_cancelled_before_it_started_is_replaced_by_the_next_that_contains_it() {
        let mut reading = entry(MERGE);
        let mut other_branch = started(2, BUILD, "push", LATER);
        other_branch.branch = Some("side".to_owned());
        let runs = [
            cancelled(1, MERGE, false),
            other_branch,
            started(3, DEPLOY, "push", LATER),
            started(4, BUILD, "push", OTHER),
            started(5, BUILD, "push", LATER),
            started(6, BUILD, "push", LATER),
        ];
        let found = one(subject(&reading), &runs[..3], &[]);
        assert_eq!(told(&found), [(1, AttachedBy::Commit)]);
        assert_eq!(found.questions.next_runs, [BUILD]);

        let found = one(subject(&reading), &runs, &[]);
        assert_eq!(found.questions.contains, [OTHER]);
        assert_eq!(found.questions.next_runs, [] as [u64; 0]);

        reading.contains.insert(OTHER.to_owned(), false);
        reading.contains.insert(LATER.to_owned(), true);
        let found = one(subject(&reading), &runs, &[]);
        assert_eq!(
            told(&found),
            [(1, AttachedBy::Commit), (5, AttachedBy::Replacement)]
        );
        assert_eq!(found.questions, Questions::default());
    }

    #[test]
    fn a_replacement_that_was_cancelled_too_is_replaced_again() {
        let mut reading = entry(MERGE);
        reading.contains.insert(LATER.to_owned(), true);
        reading.contains.insert(OTHER.to_owned(), true);
        let runs = [
            cancelled(1, MERGE, false),
            cancelled(2, LATER, false),
            started(3, BUILD, "push", OTHER),
        ];
        assert_eq!(
            told(&one(subject(&reading), &runs, &[])),
            [
                (1, AttachedBy::Commit),
                (2, AttachedBy::Replacement),
                (3, AttachedBy::Replacement)
            ]
        );
    }

    #[test]
    fn a_run_that_was_cancelled_after_it_started_is_not_replaced() {
        let mut reading = entry(MERGE);
        reading.contains.insert(LATER.to_owned(), true);
        let runs = [cancelled(1, MERGE, true), started(2, BUILD, "push", LATER)];
        assert_eq!(
            told(&one(subject(&reading), &runs, &[])),
            [(1, AttachedBy::Commit)]
        );
    }

    #[test]
    fn a_guess_is_the_first_run_after_the_merge_that_contains_it() {
        let templates = [template(DEPLOY)];
        let mut reading = entry(MERGE);
        reading.pull = Some(merged(MERGE, 2));
        let runs = [
            started(1, DEPLOY, "workflow_run", MERGE),
            started(3, DEPLOY, "workflow_run", OTHER),
            started(4, DEPLOY, "workflow_run", LATER),
            started(5, DEPLOY, "workflow_run", LATER),
        ];
        let found = one(subject(&reading), &runs[..1], &templates);
        assert!(found.runs.is_empty(), "it was created before the merge");
        assert_eq!(found.questions.next_runs, [DEPLOY]);

        reading.contains.insert(OTHER.to_owned(), false);
        let found = one(subject(&reading), &runs, &templates);
        assert_eq!(found.questions.contains, [LATER]);

        reading.contains.insert(LATER.to_owned(), true);
        let found = one(subject(&reading), &runs, &templates);
        assert_eq!(told(&found), [(4, AttachedBy::Guess)]);
        assert!(!found.is_ambiguous);
        assert_eq!(found.questions, Questions::default());
    }

    #[test]
    fn a_workflow_whose_run_the_hub_attached_is_not_guessed() {
        let reading = entry(MERGE);
        let runs = [
            started(1, DEPLOY, "workflow_run", MERGE),
            started(2, DEPLOY, "workflow_run", MERGE),
        ];
        let hub_runs = [key(2)];
        let attached = Subject {
            hub_runs: &hub_runs,
            ..subject(&reading)
        };
        let templates = [template(DEPLOY)];
        let other = entry(MERGE);
        let found = belonging(&[attached, subject(&other)], &runs, &templates);
        let told: Vec<_> = found.iter().flatten().map(told).collect();
        assert_eq!(
            told,
            [vec![(2, AttachedBy::Hub)], vec![(1, AttachedBy::Guess)]]
        );
    }

    #[test]
    fn a_guess_that_fits_two_entries_is_given_to_both_and_said() {
        let templates = [template(DEPLOY)];
        let mut first = entry(MERGE);
        first.contains.insert(LATER.to_owned(), true);
        let second = entry(LATER);
        let subjects = [subject(&first), subject(&second)];
        let runs = [
            started(1, DEPLOY, "workflow_run", LATER),
            started(2, DEPLOY, "workflow_run", LATER),
            started(3, DEPLOY, "workflow_run", LATER),
        ];
        for found in belonging(&subjects, &runs, &templates).iter().flatten() {
            assert!(found.is_ambiguous);
            assert_eq!(
                told(found),
                [(1, AttachedBy::Guess), (2, AttachedBy::Guess)]
            );
        }
        for found in belonging(&subjects, &runs[..1], &templates)
            .iter()
            .flatten()
        {
            assert!(found.is_ambiguous);
            assert_eq!(told(found), [(1, AttachedBy::Guess)]);
            assert_eq!(found.questions.next_runs, [DEPLOY]);
        }
    }

    #[test]
    fn merges_that_have_a_run_each_are_told_apart() {
        let templates = [template(DEPLOY)];
        let mut first = entry(MERGE);
        first.contains.insert(LATER.to_owned(), true);
        let mut second = entry(LATER);
        second.contains.insert(MERGE.to_owned(), false);
        let runs = [
            started(1, DEPLOY, "workflow_run", MERGE),
            started(2, DEPLOY, "workflow_run", LATER),
        ];
        let found = belonging(&[subject(&first), subject(&second)], &runs, &templates);
        assert!(found.iter().flatten().all(|found| !found.is_ambiguous));
        let told: Vec<_> = found.iter().flatten().map(told).collect();
        assert_eq!(
            told,
            [vec![(1, AttachedBy::Guess)], vec![(2, AttachedBy::Guess)]]
        );
    }

    #[test]
    fn the_guess_of_a_finished_entry_is_not_silently_given_to_another() {
        let mut first = entry(MERGE);
        first.runs = vec![FoundRun {
            key: key(1),
            attached_by: Some(AttachedBy::Guess),
        }];
        let second = entry(LATER);
        let finished = Subject {
            is_finished: true,
            ..subject(&first)
        };
        let runs = [started(1, DEPLOY, "workflow_run", LATER)];
        let found = belonging(&[finished, subject(&second)], &runs, &[template(DEPLOY)]);
        assert_eq!(found[0], None);
        assert!(found[1].as_ref().unwrap().is_ambiguous);
    }
}
