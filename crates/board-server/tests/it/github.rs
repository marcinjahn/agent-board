//! What the server reads of deployments, from a stand-in `gh` and the GitHub behind it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::sync::Arc;
use std::time::Duration;

use board_core::pull_request::PullRequest;
use board_core::task_changes::CommitId;
use board_core::workflow_run::WorkflowRun;
use board_server::GithubSettings;
use board_server::github::{
    Answered, Budget, Cause, Containment, Github, Job, Listed, Merge, Pull, Reply, Repository,
    Review, Run, Step, Tag, WaitingGate, WorkflowId,
};
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::common::github::{Gh, LEAK, LIMIT, RESETS_AT};

const RUN_URL: &str = "https://github.com/example-owner/example-repo/actions/runs/9001";
const MERGE: &str = "0123456789abcdef0123456789abcdef01234567";
const LATER: &str = "89abcdef0123456789abcdef0123456789abcdef";
const CREATED: &str = "2025-12-15T06:00:00Z";
const STARTED: &str = "2025-12-15T06:01:00Z";
const UPDATED: &str = "2025-12-15T06:02:00Z";

const PULL: &str = "pulls/42";
const RUN: &str = "actions/runs/9001?exclude_pull_requests=true";
const JOBS: &str = "actions/runs/9001/jobs?per_page=100";
const GATES: &str = "actions/runs/9001/pending_deployments";
const REVIEWS: &str = "actions/runs/9001/approvals";
const RUNS_OF_COMMIT: &str = "actions/runs?head_sha=0123456789abcdef0123456789abcdef01234567\
    &per_page=100&exclude_pull_requests=true";
const RUNS_OF_WORKFLOW: &str = "actions/workflows/7/runs?created=>=2025-12-15T06:00:00Z\
    &per_page=100&exclude_pull_requests=true";
const COMPARISON: &str = "compare/0123456789abcdef0123456789abcdef01234567\
    ...89abcdef0123456789abcdef0123456789abcdef?per_page=1";

fn at(path: &str) -> String {
    format!("repos/example-owner/example-repo/{path}")
}

fn reader(gh: &Gh) -> Github {
    Github::new(gh.settings(), Arc::default())
}

fn pull_address() -> PullRequest {
    PullRequest::from_url("https://github.com/example-owner/example-repo/pull/42")
        .expect("an address")
}

fn run_address() -> WorkflowRun {
    WorkflowRun::from_url(RUN_URL).expect("an address")
}

fn repository() -> Repository {
    Repository::new("example-owner", "example-repo").expect("a repository")
}

fn commit(text: &str) -> CommitId {
    CommitId::from_text(text).expect("a commit")
}

fn time(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

fn pull(state: &str, merged_at: Option<&str>) -> Value {
    json!({
        "state": state, "merged_at": merged_at, "merge_commit_sha": MERGE,
        "base": {"ref": "main"}, "title": "Add a wombat",
    })
}

fn run_named(name: &str) -> Value {
    json!({
        "id": 9001, "workflow_id": 7, "name": name, "event": "push", "status": "completed",
        "conclusion": "success", "head_sha": MERGE, "head_branch": "main",
        "created_at": CREATED, "run_started_at": STARTED, "updated_at": UPDATED,
        "run_attempt": 2, "html_url": "https://example.com/elsewhere",
    })
}

fn expected_run() -> Run {
    Run {
        address: run_address(),
        workflow: WorkflowId(7),
        name: "Release".to_owned(),
        event: "push".to_owned(),
        status: "completed".to_owned(),
        conclusion: Some("success".to_owned()),
        head: Some(commit(MERGE)),
        head_branch: Some("main".to_owned()),
        attempt: 2,
        created_at: Some(time(CREATED)),
        started_at: Some(time(STARTED)),
        updated_at: Some(time(UPDATED)),
    }
}

/// The value of an answer that was read, and its tag.
fn fresh<T>(reply: Reply<T>) -> (T, Option<Tag>) {
    match reply.outcome.expect("an answer") {
        Answered::Fresh { value, tag } => (value, tag),
        Answered::Unchanged => panic!("the answer is said to be unchanged"),
    }
}

#[tokio::test]
async fn a_pull_request_has_its_merge_commit_once_it_is_merged() {
    let gh = Gh::new();
    let github = reader(&gh);
    let merge = Merge {
        at: time(CREATED),
        commit: commit(MERGE),
    };

    for (state, merged_at, is_open, merge) in [
        ("open", None, true, None),
        ("closed", None, false, None),
        ("closed", Some(CREATED), false, Some(merge)),
    ] {
        gh.serves(&at(PULL), &pull(state, merged_at));

        let (read, _) = fresh(github.pull(&pull_address(), None).await);

        assert_eq!(
            read,
            Pull {
                is_open,
                base_branch: "main".to_owned(),
                merge,
            }
        );
    }
}

#[tokio::test]
async fn a_run_is_read_by_itself_by_its_commit_and_by_its_workflow() {
    let gh = Gh::new();
    let github = reader(&gh);
    let runs = json!({"total_count": 130, "workflow_runs": [run_named("Release")]});
    gh.serves(&at(RUN), &run_named("Release"));
    gh.serves(&at(RUNS_OF_COMMIT), &runs);
    gh.serves(&at(RUNS_OF_WORKFLOW), &runs);
    let listed = Listed {
        items: vec![expected_run()],
        total: 130,
    };

    let (run, _) = fresh(github.run(&run_address(), None).await);
    let of_commit = github
        .runs_of_commit(&repository(), &commit(MERGE), None)
        .await;
    let of_workflow = github
        .runs_of_workflow(&repository(), WorkflowId(7), time(CREATED), None)
        .await;

    assert_eq!(run, expected_run());
    assert_eq!(fresh(of_commit).0, listed);
    assert_eq!(fresh(of_workflow).0, listed);
}

#[tokio::test]
async fn words_that_are_new_and_members_that_are_missing_do_not_fail_a_run() {
    let gh = Gh::new();
    let bare = json!({
        "id": 9001, "workflow_id": 7, "name": null, "event": "a_new_event",
        "status": "a_new_status", "conclusion": null, "head_sha": "main",
    });
    gh.serves(&at(RUN), &bare);

    let (run, _) = fresh(reader(&gh).run(&run_address(), None).await);

    assert_eq!(
        run,
        Run {
            name: String::new(),
            event: "a_new_event".to_owned(),
            status: "a_new_status".to_owned(),
            conclusion: None,
            head: None,
            head_branch: None,
            attempt: 1,
            created_at: None,
            started_at: None,
            updated_at: None,
            ..expected_run()
        }
    );
}

#[tokio::test]
async fn a_job_has_its_link_its_times_and_its_steps() {
    let gh = Gh::new();
    let step = |name, status| {
        let conclusion = (status == "completed").then_some("success");
        json!({"name": name, "status": status, "conclusion": conclusion, "number": 1})
    };
    let jobs = json!({"total_count": 3, "jobs": [
        {
            "id": 1, "name": "Build", "status": "completed", "conclusion": "success",
            "started_at": CREATED, "completed_at": STARTED, "run_attempt": 2,
            "html_url": "https://example.com/elsewhere",
            "steps": [step("Compile", "completed")],
        },
        {
            "id": 2, "name": "Deploy", "status": "in_progress", "conclusion": null,
            "started_at": STARTED, "completed_at": null, "run_attempt": 2,
            "steps": [step("Prepare", "completed"), step("Roll out", "in_progress"),
                step("Clean up", "queued")],
        },
        {"id": 3, "name": "Announce", "status": "queued", "started_at": STARTED},
    ]});
    gh.serves(&at(JOBS), &jobs);
    let job = |id: u64, name: &str, status: &str| Job {
        id,
        name: name.to_owned(),
        url: format!("{RUN_URL}/job/{id}"),
        status: status.to_owned(),
        conclusion: None,
        attempt: 2,
        started_at: None,
        finished_at: None,
        steps: Vec::new(),
    };
    let told = |name: &str, status: &str, conclusion: Option<&str>| Step {
        name: name.to_owned(),
        status: status.to_owned(),
        conclusion: conclusion.map(str::to_owned),
    };

    let (read, _) = fresh(reader(&gh).jobs(&run_address(), None).await);

    assert_eq!(read.total, 3);
    assert_eq!(
        read.items,
        [
            Job {
                conclusion: Some("success".to_owned()),
                started_at: Some(time(CREATED)),
                finished_at: Some(time(STARTED)),
                steps: vec![told("Compile", "completed", Some("success"))],
                ..job(1, "Build", "completed")
            },
            Job {
                started_at: Some(time(STARTED)),
                steps: vec![
                    told("Prepare", "completed", Some("success")),
                    told("Roll out", "in_progress", None),
                    told("Clean up", "queued", None),
                ],
                ..job(2, "Deploy", "in_progress")
            },
            Job {
                attempt: 1,
                ..job(3, "Announce", "queued")
            },
        ]
    );
}

#[tokio::test]
async fn the_gates_of_a_run_are_those_it_waits_at_and_those_that_were_reviewed() {
    let gh = Gh::new();
    let github = reader(&gh);
    gh.serves(
        &at(GATES),
        &json!([
            {
                "environment": {"id": 5, "name": "production"}, "wait_timer": 0,
                "wait_timer_started_at": null, "current_user_can_approve": true,
                "reviewers": [{"type": "User", "reviewer": {"login": "example-user"}}],
            },
            {
                "environment": {"name": "canary"}, "wait_timer": 30,
                "wait_timer_started_at": STARTED, "current_user_can_approve": false,
            },
        ]),
    );
    gh.serves(
        &at(REVIEWS),
        &json!([{"state": "approved", "environments": [{"name": "staging"}]}]),
    );

    let (waiting, _) = fresh(github.waiting_gates(&run_address(), None).await);
    let (reviews, _) = fresh(github.gate_reviews(&run_address()).await);

    assert_eq!(
        waiting,
        [
            WaitingGate {
                environment: "production".to_owned(),
                can_approve: true,
                wait_minutes: 0,
                waiting_since: None,
            },
            WaitingGate {
                environment: "canary".to_owned(),
                can_approve: false,
                wait_minutes: 30,
                waiting_since: Some(time(STARTED)),
            },
        ]
    );
    assert_eq!(
        reviews,
        [Review {
            state: "approved".to_owned(),
            environments: vec!["staging".to_owned()],
        }]
    );

    gh.serves(&at(GATES), &json!([]));
    let (none, _) = fresh(github.waiting_gates(&run_address(), None).await);
    assert_eq!(none, []);
}

#[tokio::test]
async fn a_commit_is_contained_in_one_that_is_ahead_of_it_or_the_same() {
    let gh = Gh::new();
    let github = reader(&gh);

    for (status, expected) in [
        ("ahead", Containment::Contained),
        ("identical", Containment::Contained),
        ("behind", Containment::NotContained),
        ("diverged", Containment::NotContained),
        ("a_new_word", Containment::Unknown),
    ] {
        gh.serves(&at(COMPARISON), &json!({"status": status}));

        let reply = github
            .contains(&repository(), &commit(LATER), &commit(MERGE))
            .await;

        assert_eq!(fresh(reply).0, expected, "{status}");
    }
}

#[tokio::test]
async fn an_answer_that_did_not_change_is_said_to_be_unchanged_and_costs_nothing() {
    let gh = Gh::new();
    let github = reader(&gh);
    gh.serves(&at(PULL), &pull("open", None));
    let budget = |remaining| {
        Some(Budget {
            remaining,
            limit: LIMIT,
            resets_at: Timestamp::from_second(RESETS_AT).expect("a time"),
        })
    };

    let first = github.pull(&pull_address(), None).await;
    assert_eq!(first.budget, budget(LIMIT - 1));
    let (_, tag) = fresh(first);
    let tag = tag.expect("a tag");

    for _ in 0..2 {
        let again = github.pull(&pull_address(), Some(&tag)).await;
        assert_eq!(again.outcome, Ok(Answered::Unchanged));
        assert_eq!(again.budget, budget(LIMIT - 1));
    }

    gh.serves(&at(PULL), &pull("closed", None));
    let changed = github.pull(&pull_address(), Some(&tag)).await;
    assert_eq!(changed.budget, budget(LIMIT - 2));
    let (read, new_tag) = fresh(changed);
    assert!(!read.is_open);
    assert_ne!(new_tag, Some(tag));
}

#[tokio::test]
async fn every_repeated_read_can_be_answered_as_unchanged() {
    let gh = Gh::new();
    let github = reader(&gh);
    let runs = json!({"total_count": 0, "workflow_runs": []});
    gh.serves(&at(RUN), &run_named("Release"));
    gh.serves(&at(RUNS_OF_COMMIT), &runs);
    gh.serves(&at(RUNS_OF_WORKFLOW), &runs);
    gh.serves(&at(JOBS), &json!({"total_count": 0, "jobs": []}));
    gh.serves(&at(GATES), &json!([]));
    let (run, repository, merge) = (run_address(), repository(), commit(MERGE));
    let (workflow, since) = (WorkflowId(7), time(CREATED));

    let (_, tag) = fresh(github.run(&run, None).await);
    let again = github.run(&run, tag.as_ref()).await;
    assert_eq!(again.outcome, Ok(Answered::Unchanged));

    let (_, tag) = fresh(github.runs_of_commit(&repository, &merge, None).await);
    let again = github
        .runs_of_commit(&repository, &merge, tag.as_ref())
        .await;
    assert_eq!(again.outcome, Ok(Answered::Unchanged));

    let first = github
        .runs_of_workflow(&repository, workflow, since, None)
        .await;
    let (_, tag) = fresh(first);
    let again = github
        .runs_of_workflow(&repository, workflow, since, tag.as_ref())
        .await;
    assert_eq!(again.outcome, Ok(Answered::Unchanged));

    let (_, tag) = fresh(github.jobs(&run, None).await);
    let again = github.jobs(&run, tag.as_ref()).await;
    assert_eq!(again.outcome, Ok(Answered::Unchanged));

    let (_, tag) = fresh(github.waiting_gates(&run, None).await);
    let again = github.waiting_gates(&run, tag.as_ref()).await;
    assert_eq!(again.outcome, Ok(Answered::Unchanged));
}

#[tokio::test]
async fn each_failure_is_told_by_its_cause_and_none_repeats_what_gh_said() {
    let gh = Gh::new();
    let github = reader(&gh);
    let address = at(PULL);
    let mut causes = Vec::new();

    causes.push(github.pull(&pull_address(), None).await);
    gh.responds(&address, "403 Forbidden", &[("Retry-After", "60")], LEAK);
    causes.push(github.pull(&pull_address(), None).await);
    gh.responds(&address, "502 Bad Gateway", &[], LEAK);
    causes.push(github.pull(&pull_address(), None).await);
    gh.responds(&address, "200 OK", &[], LEAK);
    causes.push(github.pull(&pull_address(), None).await);
    gh.prints(&address, 4, LEAK);
    causes.push(github.pull(&pull_address(), None).await);
    gh.serves(&address, &pull("open", None));
    gh.leaves(0);
    causes.push(github.pull(&pull_address(), None).await);

    let until = Timestamp::from_second(RESETS_AT).ok();
    let wait = Some(Duration::from_mins(1));
    let expected = [
        (Cause::Refused, "refused"),
        (Cause::Slowed { wait }, "slowed"),
        (Cause::Failed, "failed"),
        (Cause::Failed, "failed"),
        (Cause::NoLogin, "no_login"),
        (Cause::Limit { until }, "limit"),
    ];
    assert_eq!(causes.len(), expected.len());
    for (reply, (cause, word)) in causes.into_iter().zip(expected) {
        assert!(!format!("{reply:?}").contains(LEAK));
        assert_eq!(reply.outcome, Err(cause));
        assert_eq!(cause.as_str(), word);
        assert!(!cause.to_string().contains(LEAK));
    }
}

#[tokio::test]
async fn a_read_that_takes_too_long_or_has_no_gh_is_told_by_its_cause() {
    let gh = Gh::new();
    gh.holds_read(&at(PULL), &pull("open", None));
    let hasty = GithubSettings {
        timeout: Duration::from_millis(100),
        ..gh.settings()
    };
    let missing = GithubSettings {
        program: gh.program().with_extension("away").into(),
        ..gh.settings()
    };

    for (settings, cause, word) in [
        (hasty, Cause::Timeout, "timeout"),
        (missing, Cause::Failed, "failed"),
    ] {
        let github = Github::new(settings, Arc::default());

        let reply = github.pull(&pull_address(), None).await;

        assert_eq!(reply.outcome, Err(cause));
        assert_eq!(reply.budget, None);
        assert_eq!(cause.as_str(), word);
    }
}

#[tokio::test]
async fn text_from_github_is_kept_as_text_and_reaches_no_argument() {
    const EVIL: &str = "--method DELETE $(touch pwned) `id`; 'x' \"y\" @/etc/passwd\n|&<>*?";
    let gh = Gh::new();
    let github = reader(&gh);
    let mut run = run_named(EVIL);
    for member in ["event", "status", "head_branch", "html_url", "head_sha"] {
        run[member] = json!(EVIL);
    }
    let runs = json!({"total_count": 1, "workflow_runs": [run]});
    gh.serves(&at(RUNS_OF_COMMIT), &runs);
    gh.serves(&at(RUNS_OF_WORKFLOW), &runs);
    let job = json!({
        "id": 1, "name": EVIL, "status": "in_progress",
        "steps": [{"name": EVIL, "status": "in_progress"}],
    });
    let jobs = json!({"total_count": 1, "jobs": [job]}).to_string();
    let evil_tag = [("Etag", "\"$(touch pwned)\"")];
    gh.responds(&at(JOBS), "200 OK", &evil_tag, &jobs);
    gh.serves(&at(GATES), &json!([{"environment": {"name": EVIL}}]));

    let of_commit = github
        .runs_of_commit(&repository(), &commit(MERGE), None)
        .await;
    let (listed, _) = fresh(of_commit);
    let run = &listed.items[0];
    let (jobs, tag) = fresh(github.jobs(&run.address, None).await);
    fresh(github.jobs(&run.address, tag.as_ref()).await);
    let (gates, _) = fresh(github.waiting_gates(&run.address, None).await);
    let next = github
        .runs_of_workflow(&repository(), run.workflow, time(CREATED), None)
        .await;
    fresh(next);

    assert_eq!(run.name, EVIL);
    assert_eq!(run.address.url(), RUN_URL);
    assert_eq!(run.head, None);
    assert_eq!(jobs.items[0].name, EVIL);
    assert_eq!(jobs.items[0].steps[0].name, EVIL);
    assert_eq!(jobs.items[0].url, format!("{RUN_URL}/job/1"));
    assert_eq!(gates[0].environment, EVIL);
    assert_eq!(tag, None);
    let mut addresses = Vec::new();
    for mut arguments in gh.reads() {
        addresses.push(arguments.pop().expect("an address"));
        assert_eq!(
            arguments,
            [
                "api",
                "--hostname",
                "github.com",
                "--method",
                "GET",
                "--include"
            ]
        );
    }
    assert_eq!(
        addresses,
        [RUNS_OF_COMMIT, JOBS, JOBS, GATES, RUNS_OF_WORKFLOW].map(at)
    );
}

#[tokio::test]
async fn a_long_name_is_cut_between_two_characters() {
    let gh = Gh::new();
    gh.serves(&at(RUN), &run_named(&"\u{e4}".repeat(300)));

    let (run, _) = fresh(reader(&gh).run(&run_address(), None).await);

    assert_eq!(run.name, "\u{e4}".repeat(255));
}

#[tokio::test]
async fn a_repository_that_cannot_be_is_not_asked_for() {
    let gh = Gh::new();
    let address = WorkflowRun::from_url("https://github.com/example-owner/../actions/runs/9001")
        .expect("an address by its form");

    let reply = reader(&gh).run(&address, None).await;

    assert_eq!(reply.outcome, Err(Cause::Refused));
    assert_eq!(gh.reads().len(), 0);
}
