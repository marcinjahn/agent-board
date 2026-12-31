//! Every question the server can put to `gh`. The arguments of a call are made here alone, and no
//! variant can say anything that changes something on GitHub.

use board_core::commit_address::CommitAddress;
use board_core::pull_request::PullRequest;
use board_core::task_changes::CommitId;
use board_core::time::format_seconds;
use board_core::workflow_run::WorkflowRun;
use jiff::Timestamp;

use super::response::Tag;

/// Without a host `gh` asks its default one, which need not be that of the address.
const HOST: &str = "github.com";

/// How many runs a list of them holds at most, the most GitHub gives in one page.
pub const RUNS_PAGE: usize = 100;

/// The fields of the answer that `github.rs` reads of a pull request.
const PULL_REQUEST_FIELDS: &str = "state,isDraft,reviewDecision,statusCheckRollup,headRefOid,title";

/// Asks for the checks of one commit, its check runs and commit statuses taken together. The
/// address goes in as variables only, never into this text.
pub(super) const COMMIT_CHECKS_QUERY: &str = "query($owner: String!, $name: String!, $oid: GitObjectID!) \
    { repository(owner: $owner, name: $name) { object(oid: $oid) \
    { ... on Commit { statusCheckRollup { state } } } } }";

/// A repository on GitHub, in parts that can stand in a path of its API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    owner: String,
    name: String,
}

impl Repository {
    /// `None` for an owner or a name that GitHub gives to none.
    #[must_use]
    pub fn new(owner: &str, name: &str) -> Option<Self> {
        let is_made_of = |text: &str, others: &[u8]| {
            !text.is_empty()
                && text
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || others.contains(&byte))
        };
        let is_name = is_made_of(name, b"-_.") && !matches!(name, "." | "..");
        (is_made_of(owner, b"-") && is_name).then(|| Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    #[must_use]
    pub fn of_pull_request(address: &PullRequest) -> Option<Self> {
        Self::new(address.owner(), address.repository())
    }

    #[must_use]
    pub fn of_run(address: &WorkflowRun) -> Option<Self> {
        Self::new(address.owner(), address.repository())
    }

    /// The address of the run `id` of this repository.
    pub(crate) fn run(&self, id: u64) -> Option<WorkflowRun> {
        WorkflowRun::from_url(&format!(
            "https://{HOST}/{}/{}/actions/runs/{id}",
            self.owner, self.name
        ))
    }

    /// The address of the pull request `number` of this repository.
    pub(crate) fn pull_request(&self, number: u64) -> Option<PullRequest> {
        PullRequest::from_url(&format!(
            "https://{HOST}/{}/{}/pull/{number}",
            self.owner, self.name
        ))
    }
}

/// The number GitHub gives a workflow, the same for all of its runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WorkflowId(pub u64);

#[derive(Debug, Clone, Copy)]
pub(super) enum Call<'a> {
    PullRequestState(&'a PullRequest),
    CommitChecks(&'a CommitAddress),
    /// Answered with its status line and headers, and with those alone when nothing changed since
    /// the answer that had the tag `last`.
    Rest {
        repository: &'a Repository,
        resource: Resource<'a>,
        last: Option<&'a Tag>,
    },
}

/// What of a repository is read through GitHub's REST interface.
#[derive(Debug, Clone, Copy)]
pub(super) enum Resource<'a> {
    PullRequest(u64),
    RunsOfCommit(&'a CommitId),
    RunsOfWorkflow {
        workflow: WorkflowId,
        since: Timestamp,
    },
    Run(u64),
    Jobs(u64),
    WaitingGates(u64),
    PassedGates(u64),
    Comparison {
        base: &'a CommitId,
        head: &'a CommitId,
    },
}

impl Call<'_> {
    pub(super) fn arguments(&self) -> Vec<String> {
        match self {
            Self::PullRequestState(address) => {
                words(&["pr", "view", &address.url(), "--json", PULL_REQUEST_FIELDS])
            }
            // `-f` takes a value as the text it is; `-F` would read a file for one that starts
            // with `@`.
            Self::CommitChecks(address) => words(&[
                "api",
                "graphql",
                "--hostname",
                HOST,
                "-f",
                &format!("query={COMMIT_CHECKS_QUERY}"),
                "-f",
                &format!("owner={}", address.owner()),
                "-f",
                &format!("name={}", address.repository()),
                "-f",
                &format!("oid={}", address.sha()),
            ]),
            Self::Rest {
                repository,
                resource,
                last,
            } => {
                let mut arguments =
                    words(&["api", "--hostname", HOST, "--method", "GET", "--include"]);
                if let Some(tag) = last {
                    arguments.push("-H".to_owned());
                    arguments.push(format!("If-None-Match: {}", tag.as_str()));
                }
                arguments.push(format!(
                    "repos/{}/{}/{}",
                    repository.owner,
                    repository.name,
                    resource.path()
                ));
                arguments
            }
        }
    }
}

impl Resource<'_> {
    fn path(&self) -> String {
        match self {
            Self::PullRequest(number) => format!("pulls/{number}"),
            Self::RunsOfCommit(commit) => format!(
                "actions/runs?head_sha={}&per_page={RUNS_PAGE}&exclude_pull_requests=true",
                commit.as_str()
            ),
            // The branch is not named: it is text from GitHub, so it is compared in the answer.
            Self::RunsOfWorkflow { workflow, since } => format!(
                "actions/workflows/{}/runs?created=>={}&per_page={RUNS_PAGE}&exclude_pull_requests=true",
                workflow.0,
                format_seconds(*since)
            ),
            Self::Run(id) => format!("actions/runs/{id}?exclude_pull_requests=true"),
            Self::Jobs(id) => format!("actions/runs/{id}/jobs?per_page=100"),
            Self::WaitingGates(id) => format!("actions/runs/{id}/pending_deployments"),
            Self::PassedGates(id) => format!("actions/runs/{id}/approvals"),
            Self::Comparison { base, head } => {
                format!("compare/{}...{}?per_page=1", base.as_str(), head.as_str())
            }
        }
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MERGE: &str = "0123456789abcdef0123456789abcdef01234567";
    const LATER: &str = "89abcdef0123456789abcdef0123456789abcdef";
    const REST: [&str; 6] = [
        "api",
        "--hostname",
        "github.com",
        "--method",
        "GET",
        "--include",
    ];

    fn repository() -> Repository {
        Repository::new("example-owner", "example.repo").expect("a repository")
    }

    fn commit(text: &str) -> CommitId {
        CommitId::from_text(text).expect("a commit")
    }

    /// The path each resource is read at, matched without a wildcard so that a new one has to be
    /// given its own here.
    fn expected_path(resource: &Resource<'_>) -> &'static str {
        match resource {
            Resource::PullRequest(_) => "pulls/42",
            Resource::RunsOfCommit(_) => {
                "actions/runs?head_sha=0123456789abcdef0123456789abcdef01234567&per_page=100\
                 &exclude_pull_requests=true"
            }
            Resource::RunsOfWorkflow { .. } => {
                "actions/workflows/7/runs?created=>=2025-12-15T06:00:00Z&per_page=100\
                 &exclude_pull_requests=true"
            }
            Resource::Run(_) => "actions/runs/9001?exclude_pull_requests=true",
            Resource::Jobs(_) => "actions/runs/9001/jobs?per_page=100",
            Resource::WaitingGates(_) => "actions/runs/9001/pending_deployments",
            Resource::PassedGates(_) => "actions/runs/9001/approvals",
            Resource::Comparison { .. } => {
                "compare/0123456789abcdef0123456789abcdef01234567\
                 ...89abcdef0123456789abcdef0123456789abcdef?per_page=1"
            }
        }
    }

    #[test]
    fn every_rest_call_is_a_get_of_one_path_on_github() {
        let (repository, merge, later) = (repository(), commit(MERGE), commit(LATER));
        let tag = Tag::from_text(r#"W/"0a1b""#).expect("a tag");
        let since = "2025-12-15T06:00:00Z".parse().expect("a time");
        let resources = [
            Resource::PullRequest(42),
            Resource::RunsOfCommit(&merge),
            Resource::RunsOfWorkflow {
                workflow: WorkflowId(7),
                since,
            },
            Resource::Run(9001),
            Resource::Jobs(9001),
            Resource::WaitingGates(9001),
            Resource::PassedGates(9001),
            Resource::Comparison {
                base: &merge,
                head: &later,
            },
        ];

        for resource in resources {
            let path = format!(
                "repos/example-owner/example.repo/{}",
                expected_path(&resource)
            );
            let arguments = |last| {
                Call::Rest {
                    repository: &repository,
                    resource,
                    last,
                }
                .arguments()
            };

            assert_eq!(arguments(None), [&REST[..], &[path.as_str()]].concat());
            assert_eq!(
                arguments(Some(&tag)),
                [
                    &REST[..],
                    &["-H", r#"If-None-Match: W/"0a1b""#, path.as_str()]
                ]
                .concat()
            );
        }
    }

    #[test]
    fn the_calls_that_are_no_get_view_a_pull_request_or_send_the_one_query() {
        let pull = PullRequest::from_url("https://github.com/example-owner/example-repo/pull/42")
            .expect("an address");
        let commit = CommitAddress::from_url(&format!(
            "https://github.com/example-owner/example-repo/commit/{MERGE}"
        ))
        .expect("an address");

        let view = Call::PullRequestState(&pull).arguments();
        let checks = Call::CommitChecks(&commit).arguments();

        assert_eq!(view[..2], ["pr", "view"]);
        assert!(view[2].starts_with("https://github.com/"));
        assert_eq!(checks[..4], ["api", "graphql", "--hostname", "github.com"]);
        assert_eq!(checks[5], format!("query={COMMIT_CHECKS_QUERY}"));
        assert!(COMMIT_CHECKS_QUERY.starts_with("query("));
        assert!(!COMMIT_CHECKS_QUERY.contains("mutation"));
    }

    #[test]
    fn a_repository_is_made_of_parts_that_stay_in_their_place_of_a_path() {
        for (owner, name) in [
            ("", "repo"),
            ("owner", ""),
            ("owner", "."),
            ("owner", ".."),
            ("owner", "a/b"),
            ("owner", "a?b"),
            ("owner", "a%2fb"),
            ("owner", "a b"),
            ("own.er", "repo"),
            ("owner/x", "repo"),
        ] {
            assert_eq!(Repository::new(owner, name), None, "{owner:?} {name:?}");
        }
        for name in ["repo", ".github", "a.b_c-d", "..."] {
            assert!(Repository::new("example-owner", name).is_some(), "{name}");
        }
    }
}
