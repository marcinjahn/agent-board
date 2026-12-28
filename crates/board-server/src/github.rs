//! What GitHub says of a pull request or a commit, through the `gh` of the machine the server
//! runs on.

use std::ffi::{OsStr, OsString};
use std::io;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use board_core::commit_address::CommitAddress;
use board_core::pull_request::PullRequest;
use board_core::task_changes::CommitId;
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// The fields `gh` is asked for, those of [`Answer`].
const FIELDS: &str = "state,isDraft,reviewDecision,statusCheckRollup,headRefOid";

/// Asks for the checks of one commit, its check runs and commit statuses taken together. The
/// address goes in as variables only, never into this text.
const COMMIT_CHECKS_QUERY: &str = "query($owner: String!, $name: String!, $oid: GitObjectID!) \
    { repository(owner: $owner, name: $name) { object(oid: $oid) \
    { ... on Commit { statusCheckRollup { state } } } } }";

/// Keeps `gh` from asking anything, from telling of a newer release and from colouring what it
/// prints.
const ENVIRONMENT: [(&str, &str); 3] = [
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("NO_COLOR", "1"),
];

/// How GitHub is asked.
#[derive(Debug, Clone)]
pub struct GithubSettings {
    /// The `gh` to run, looked up on `PATH` unless it is a path (default `gh`).
    pub program: OsString,
    /// How long one question may take before the program is killed (default 10 s).
    pub timeout: Duration,
}

impl Default for GithubSettings {
    fn default() -> Self {
        Self {
            program: "gh".into(),
            timeout: Duration::from_secs(10),
        }
    }
}

/// What was read of one pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestReading {
    pub state: PrState,
    /// `None` for a pull request without checks.
    pub checks: Option<Checks>,
    /// The commit its branch ends at, `None` if the answer names none.
    pub head: Option<CommitId>,
}

/// The state of a pull request, as the board's `prState` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    Open,
    Draft,
    Approved,
    ChangesRequested,
    Merged,
    Closed,
}

impl PrState {
    /// The value of an item's `prState`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::ChangesRequested => "changes_requested",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }
}

/// The checks of a pull request or a commit taken together, as the board's `checks` names them.
/// They are ordered from the best to the worst, and the worst one stands for all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Checks {
    Passing,
    Running,
    Failing,
}

impl Checks {
    /// The value of an item's `checks`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Passing => "passing",
            Self::Running => "running",
            Self::Failing => "failing",
        }
    }
}

/// Why GitHub's answer was not read. No reason holds anything that `gh` printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotRead {
    #[error("gh could not be started: {0}")]
    NotStarted(io::ErrorKind),
    #[error("gh did not answer in time")]
    TimedOut,
    #[error("gh failed: {0}")]
    Failed(ExitStatus),
    #[error("gh gave no answer that can be read")]
    Unreadable,
    #[error("gh named a state that is not known")]
    UnknownState,
}

/// Asks `gh` for the state and the checks of the pull request at `address`.
///
/// # Errors
///
/// [`NotRead`] when the program cannot be started, does not finish within the limit of the
/// settings (it is killed then), fails, or answers with something else than what was asked for.
pub async fn read_pull_request(
    settings: &GithubSettings,
    address: &PullRequest,
) -> Result<PullRequestReading, NotRead> {
    let url = address.url();
    let output = run(settings, ["pr", "view", &url, "--json", FIELDS]).await?;
    reading(&output)
}

/// Asks `gh` for the checks of the commit at `address`; `None` for a commit without checks.
///
/// # Errors
///
/// [`NotRead`] as for [`read_pull_request`]; also when GitHub shows no such repository or commit.
pub async fn read_commit_checks(
    settings: &GithubSettings,
    address: &CommitAddress,
) -> Result<Option<Checks>, NotRead> {
    let query = format!("query={COMMIT_CHECKS_QUERY}");
    let owner = format!("owner={}", address.owner());
    let name = format!("name={}", address.repository());
    let oid = format!("oid={}", address.sha());
    // Without a host `gh` asks its default one, which need not be that of the address. `-f` takes
    // a value as the text it is; `-F` would read a file for one that starts with `@`.
    let output = run(
        settings,
        [
            "api",
            "graphql",
            "--hostname",
            "github.com",
            "-f",
            &query,
            "-f",
            &owner,
            "-f",
            &name,
            "-f",
            &oid,
        ],
    )
    .await?;
    commit_checks(&output)
}

/// Runs `gh` with `arguments` and gives what it printed, if it ended well and in time.
async fn run(
    settings: &GithubSettings,
    arguments: impl IntoIterator<Item = impl AsRef<OsStr>>,
) -> Result<Vec<u8>, NotRead> {
    let mut child = Command::new(&settings.program)
        .args(arguments)
        .envs(ENVIRONMENT)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| NotRead::NotStarted(error.kind()))?;
    let mut stdout = child.stdout.take();
    let mut output = Vec::new();
    // The pipe is emptied while the program is waited for: a long answer would otherwise fill it
    // and keep the program from ending.
    let finished = tokio::time::timeout(settings.timeout, async {
        tokio::try_join!(
            async {
                match &mut stdout {
                    Some(stdout) => stdout.read_to_end(&mut output).await,
                    None => Ok(0),
                }
            },
            child.wait(),
        )
    })
    .await;
    let Ok(finished) = finished else {
        // Waits for the killed program, so that none is left behind. It fails only for a program
        // that has ended already.
        let _ = child.kill().await;
        return Err(NotRead::TimedOut);
    };
    let (_, status) = finished.map_err(|_| NotRead::Unreadable)?;
    if !status.success() {
        return Err(NotRead::Failed(status));
    }
    Ok(output)
}

/// The answer of `gh pr view --json`, in the fields of [`FIELDS`].
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    state: String,
    #[serde(default)]
    is_draft: bool,
    review_decision: Option<String>,
    status_check_rollup: Option<Vec<Check>>,
    head_ref_oid: Option<String>,
}

/// One entry of the rollup: a check run, which ends with a `conclusion`, or a commit status,
/// which has a `state`.
#[derive(Deserialize)]
struct Check {
    conclusion: Option<String>,
    state: Option<String>,
}

fn reading(output: &[u8]) -> Result<PullRequestReading, NotRead> {
    let answer: Answer = serde_json::from_slice(output).map_err(|_| NotRead::Unreadable)?;
    Ok(PullRequestReading {
        state: pr_state(&answer)?,
        checks: answer
            .status_check_rollup
            .iter()
            .flatten()
            .map(outcome)
            .max(),
        head: answer.head_ref_oid.as_deref().and_then(CommitId::from_text),
    })
}

fn pr_state(answer: &Answer) -> Result<PrState, NotRead> {
    Ok(match answer.state.as_str() {
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        "OPEN" if answer.is_draft => PrState::Draft,
        "OPEN" => match answer.review_decision.as_deref() {
            Some("APPROVED") => PrState::Approved,
            Some("CHANGES_REQUESTED") => PrState::ChangesRequested,
            _ => PrState::Open,
        },
        _ => return Err(NotRead::UnknownState),
    })
}

/// A check run that has not ended has no conclusion, or an empty one, and counts as running, as
/// does any word not known here.
fn outcome(check: &Check) -> Checks {
    match check.conclusion.as_deref().or(check.state.as_deref()) {
        Some(
            "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
            | "STALE",
        ) => Checks::Failing,
        Some("SUCCESS" | "NEUTRAL" | "SKIPPED") => Checks::Passing,
        _ => Checks::Running,
    }
}

/// The answer to [`COMMIT_CHECKS_QUERY`].
#[derive(Deserialize)]
struct CommitAnswer {
    data: CommitData,
}

#[derive(Deserialize)]
struct CommitData {
    repository: Option<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    object: Option<Commit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    // Has to be there, though it may be null: an object that is no commit comes without it.
    #[serde(deserialize_with = "Option::deserialize")]
    status_check_rollup: Option<Rollup>,
}

#[derive(Deserialize)]
struct Rollup {
    state: String,
}

fn commit_checks(output: &[u8]) -> Result<Option<Checks>, NotRead> {
    let answer: CommitAnswer = serde_json::from_slice(output).map_err(|_| NotRead::Unreadable)?;
    let commit = answer
        .data
        .repository
        .and_then(|repository| repository.object)
        .ok_or(NotRead::Unreadable)?;
    commit
        .status_check_rollup
        .map(|rollup| match rollup.state.as_str() {
            "SUCCESS" => Ok(Checks::Passing),
            "PENDING" | "EXPECTED" => Ok(Checks::Running),
            "FAILURE" | "ERROR" => Ok(Checks::Failing),
            _ => Err(NotRead::UnknownState),
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use serde_json::{Value, json};

    use super::*;

    const URL: &str = "https://github.com/example-owner/example-repo/pull/42";

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn address() -> PullRequest {
        PullRequest::from_url(URL).expect("an address")
    }

    fn commit_address() -> CommitAddress {
        let url = format!("https://github.com/example-owner/example-repo/commit/{SHA}");
        CommitAddress::from_url(&url).expect("an address")
    }

    fn read_commit_object(object: &Value) -> Result<Option<Checks>, NotRead> {
        let answer = json!({"data": {"repository": {"object": object}}});
        commit_checks(answer.to_string().as_bytes())
    }

    fn read_rollup(state: &str) -> Result<Option<Checks>, NotRead> {
        read_commit_object(&json!({"statusCheckRollup": {"state": state}}))
    }

    /// A stand-in `gh` in `directory` that runs `text`.
    fn stand_in(directory: &Path, text: &str) -> GithubSettings {
        let path = directory.join("gh");
        fs::write(&path, format!("#!/bin/sh\n{text}\n")).expect("script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
        GithubSettings {
            program: path.into(),
            ..GithubSettings::default()
        }
    }

    async fn read_from(text: &str) -> Result<PullRequestReading, NotRead> {
        let directory = tempfile::tempdir().expect("temporary directory");
        read_pull_request(&stand_in(directory.path(), text), &address()).await
    }

    fn read_answer(answer: &Value) -> Result<PullRequestReading, NotRead> {
        reading(answer.to_string().as_bytes())
    }

    fn checks_of(rollup: &Value) -> Option<Checks> {
        read_answer(&json!({"state": "OPEN", "statusCheckRollup": rollup}))
            .expect("an answer")
            .checks
    }

    fn run(conclusion: &str) -> Value {
        json!({"__typename": "CheckRun", "status": "COMPLETED", "conclusion": conclusion})
    }

    fn commit_status(state: &str) -> Value {
        json!({"__typename": "StatusContext", "state": state})
    }

    #[test]
    fn the_state_follows_from_the_state_the_draft_mark_and_the_review_decision() {
        let cases = [
            ("MERGED", false, json!("APPROVED"), "merged"),
            ("MERGED", true, json!(null), "merged"),
            ("CLOSED", false, json!("CHANGES_REQUESTED"), "closed"),
            ("CLOSED", true, json!(""), "closed"),
            ("OPEN", true, json!("APPROVED"), "draft"),
            ("OPEN", false, json!("APPROVED"), "approved"),
            (
                "OPEN",
                false,
                json!("CHANGES_REQUESTED"),
                "changes_requested",
            ),
            ("OPEN", false, json!("REVIEW_REQUIRED"), "open"),
            ("OPEN", false, json!("A_NEW_DECISION"), "open"),
            ("OPEN", false, json!(""), "open"),
            ("OPEN", false, json!(null), "open"),
        ];

        for (state, is_draft, decision, expected) in cases {
            let answer = json!({"state": state, "isDraft": is_draft, "reviewDecision": decision});
            assert_eq!(
                read_answer(&answer).map(|reading| reading.state.as_str()),
                Ok(expected),
                "{answer}"
            );
        }
    }

    #[test]
    fn a_check_counts_by_its_conclusion_or_its_state() {
        let failing = [
            "FAILURE",
            "ERROR",
            "TIMED_OUT",
            "CANCELLED",
            "ACTION_REQUIRED",
            "STARTUP_FAILURE",
            "STALE",
        ];
        let passing = ["SUCCESS", "NEUTRAL", "SKIPPED"];
        let running = ["PENDING", "EXPECTED", "A_NEW_WORD", ""];

        for (words, expected) in [
            (&failing[..], Checks::Failing),
            (&passing[..], Checks::Passing),
            (&running[..], Checks::Running),
        ] {
            for word in words {
                for check in [run(word), commit_status(word)] {
                    assert_eq!(checks_of(&json!([check])), Some(expected), "{check}");
                }
            }
        }
    }

    #[test]
    fn a_check_without_a_result_is_running() {
        for check in [
            json!({"status": "IN_PROGRESS", "conclusion": null}),
            json!({"status": "QUEUED", "conclusion": ""}),
            json!({"status": "IN_PROGRESS"}),
            json!({"state": null}),
        ] {
            assert_eq!(checks_of(&json!([check])), Some(Checks::Running), "{check}");
        }
    }

    #[test]
    fn the_worst_check_decides_for_all_of_them() {
        let cases = [
            (
                json!([run("SUCCESS"), commit_status("SUCCESS"), run("SKIPPED")]),
                Checks::Passing,
            ),
            (
                json!([run("SUCCESS"), commit_status("PENDING"), run("NEUTRAL")]),
                Checks::Running,
            ),
            (
                json!([commit_status("PENDING"), run("FAILURE"), run("SUCCESS")]),
                Checks::Failing,
            ),
            (
                json!([commit_status("ERROR"), {"status": "IN_PROGRESS", "conclusion": null}]),
                Checks::Failing,
            ),
        ];

        for (rollup, expected) in cases {
            assert_eq!(checks_of(&rollup), Some(expected), "{rollup}");
        }
    }

    #[test]
    fn a_pull_request_without_checks_has_none() {
        assert_eq!(checks_of(&json!([])), None);
        assert_eq!(checks_of(&json!(null)), None);
        assert_eq!(
            read_answer(&json!({"state": "OPEN"})),
            Ok(PullRequestReading {
                state: PrState::Open,
                checks: None,
                head: None,
            })
        );
    }

    #[tokio::test]
    async fn the_head_of_a_pull_request_is_the_commit_its_answer_names() {
        for (named, head) in [
            (
                format!(r#","headRefOid":"{SHA}""#),
                CommitId::from_text(SHA),
            ),
            (String::new(), None),
            (r#","headRefOid":null"#.to_owned(), None),
            (r#","headRefOid":"--output=/x""#.to_owned(), None),
            (r#","headRefOid":"main""#.to_owned(), None),
        ] {
            let read = read_from(&format!(r#"printf '%s' '{{"state":"OPEN"{named}}}'"#)).await;

            assert_eq!(read.map(|read| read.head), Ok(head), "{named}");
        }
    }

    #[test]
    fn an_unknown_state_is_not_read() {
        for state in ["LOCKED", "open", ""] {
            assert_eq!(
                read_answer(&json!({"state": state})),
                Err(NotRead::UnknownState),
                "{state:?}"
            );
        }
    }

    #[test]
    fn output_that_is_no_such_answer_is_not_read() {
        for output in [
            "",
            "no pull requests found",
            "[]",
            "{}",
            r#"{"state": 1}"#,
            r#"{"state": "OPEN", "statusCheckRollup": "SUCCESS"}"#,
            r#"{"state": "OPEN"} trailing"#,
        ] {
            assert_eq!(
                reading(output.as_bytes()),
                Err(NotRead::Unreadable),
                "{output:?}"
            );
        }
    }

    #[test]
    fn the_checks_of_a_commit_follow_from_the_state_of_its_rollup() {
        let cases = [
            ("SUCCESS", Checks::Passing),
            ("PENDING", Checks::Running),
            ("EXPECTED", Checks::Running),
            ("FAILURE", Checks::Failing),
            ("ERROR", Checks::Failing),
        ];

        for (state, expected) in cases {
            assert_eq!(read_rollup(state), Ok(Some(expected)), "{state}");
        }
    }

    #[test]
    fn a_commit_without_checks_has_none() {
        assert_eq!(
            read_commit_object(&json!({"statusCheckRollup": null})),
            Ok(None)
        );
    }

    #[test]
    fn an_unknown_state_of_a_rollup_is_not_read() {
        for state in ["NEUTRAL", "success", ""] {
            assert_eq!(read_rollup(state), Err(NotRead::UnknownState), "{state:?}");
        }
    }

    #[test]
    fn output_that_shows_no_commit_is_not_read() {
        for output in [
            "",
            "{}",
            r#"{"data": null}"#,
            r#"{"data": {"repository": null}}"#,
            r#"{"data": {"repository": {"object": null}}}"#,
            // An object that is no commit.
            r#"{"data": {"repository": {"object": {}}}}"#,
            r#"{"data": {"repository": {"object": {"statusCheckRollup": "SUCCESS"}}}}"#,
        ] {
            assert_eq!(
                commit_checks(output.as_bytes()),
                Err(NotRead::Unreadable),
                "{output:?}"
            );
        }
    }

    #[tokio::test]
    async fn gh_is_asked_for_the_commit_with_the_address_in_variables() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let record = directory.path().join("record");
        let settings = stand_in(
            directory.path(),
            &format!(
                r#"printf '%s\n' "$@" > '{record}'
printf '%s' '{{"data":{{"repository":{{"object":{{"statusCheckRollup":{{"state":"PENDING"}}}}}}}}}}'"#,
                record = record.display()
            ),
        );

        let read = read_commit_checks(&settings, &commit_address()).await;

        assert_eq!(read, Ok(Some(Checks::Running)));
        assert_eq!(
            fs::read_to_string(record).expect("recorded"),
            format!(
                "api\ngraphql\n--hostname\ngithub.com\n-f\nquery={COMMIT_CHECKS_QUERY}\n\
                 -f\nowner=example-owner\n-f\nname=example-repo\n-f\noid={SHA}\n"
            )
        );
        assert!(!COMMIT_CHECKS_QUERY.contains("mutation"));
    }

    #[tokio::test]
    async fn gh_is_asked_for_the_address_and_its_answer_is_read() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let record = directory.path().join("record");
        let settings = stand_in(
            directory.path(),
            &format!(
                r#"printf '%s\n' "$@" "$GH_PROMPT_DISABLED" "$GH_NO_UPDATE_NOTIFIER" "$NO_COLOR" "${{PATH:+inherited}}" > '{record}'
readlink /proc/$$/fd/0 /proc/$$/fd/2 >> '{record}'
printf '%s' '{{"state":"OPEN","isDraft":false,"reviewDecision":"APPROVED","statusCheckRollup":[{{"status":"COMPLETED","conclusion":"SUCCESS"}}],"headRefOid":"{SHA}"}}'"#,
                record = record.display()
            ),
        );

        let read = read_pull_request(&settings, &address()).await;

        assert_eq!(
            read,
            Ok(PullRequestReading {
                state: PrState::Approved,
                checks: Some(Checks::Passing),
                head: CommitId::from_text(SHA),
            })
        );
        assert_eq!(
            fs::read_to_string(record).expect("recorded"),
            format!(
                "pr\nview\n{URL}\n--json\nstate,isDraft,reviewDecision,statusCheckRollup,headRefOid\n\
                 1\n1\n1\ninherited\n/dev/null\n/dev/null\n"
            )
        );
    }

    #[tokio::test]
    async fn a_failed_exit_is_not_read_whatever_was_printed() {
        let read = read_from(r#"printf '%s' '{"state":"OPEN"}'; exit 4"#).await;

        assert!(
            matches!(read, Err(NotRead::Failed(status)) if status.code() == Some(4)),
            "{read:?}"
        );
    }

    #[tokio::test]
    async fn garbage_is_not_read() {
        assert_eq!(
            read_from(r"printf '\377 not an answer'").await,
            Err(NotRead::Unreadable)
        );
    }

    #[tokio::test]
    async fn a_program_that_is_missing_is_not_read() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let settings = GithubSettings {
            program: directory.path().join("gh").into(),
            ..GithubSettings::default()
        };

        assert_eq!(
            read_pull_request(&settings, &address()).await,
            Err(NotRead::NotStarted(io::ErrorKind::NotFound))
        );
    }

    #[tokio::test]
    async fn a_program_that_hangs_is_killed_when_its_time_is_up() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let record = directory.path().join("pid");
        let settings = GithubSettings {
            timeout: Duration::from_secs(2),
            ..stand_in(
                directory.path(),
                &format!("printf '%s' $$ > '{}'\nexec sleep 60", record.display()),
            )
        };

        let read = read_pull_request(&settings, &address()).await;

        assert_eq!(read, Err(NotRead::TimedOut));
        let pid = fs::read_to_string(record).expect("the program started");
        assert!(!Path::new("/proc").join(pid).exists());
    }

    #[tokio::test]
    async fn an_answer_larger_than_a_pipe_holds_is_read() {
        let read = read_from(
            r#"printf '{"state":"MERGED","statusCheckRollup":['
i=0
while [ "$i" -lt 5000 ]; do
  printf '{"status":"COMPLETED","conclusion":"SUCCESS"},'
  i=$((i + 1))
done
printf '{"state":"FAILURE"}]}'"#,
        )
        .await;

        assert_eq!(
            read,
            Ok(PullRequestReading {
                state: PrState::Merged,
                checks: Some(Checks::Failing),
                head: None,
            })
        );
    }
}
