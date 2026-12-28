//! Pull requests that list themselves, along the whole path: a hook of a launched session reports
//! the call that opened one, and the real board server makes its item and follows what a stand-in
//! `gh` says of it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;

use crate::pty::{
    HookedSession, LinkedWorld, Location, PATIENCE, hook_sample, hooked_world, hooked_world_with,
    link_launcher_tools, path_arg, report_dir, wait_until,
};
use serde_json::{Value, json};
use tempfile::TempDir;

/// The pull request of the main session's `gh pr create`.
const FIRST: u32 = 1;
/// The pull request of the subagent's `gh pr create`.
const SUBAGENTS: u32 = 5;
/// The pull request that `gh pr create` found open already.
const EXISTING: u32 = 7;

fn url(number: u32) -> String {
    format!("https://github.com/example-owner/example-repo/pull/{number}")
}

fn automatic_id(number: u32) -> String {
    format!("pr-example-owner-example-repo-{number}")
}

/// A `gh` on the server's `PATH` that knows the pull requests a test tells it of and fails for any
/// other.
struct Gh {
    answers: TempDir,
}

impl Gh {
    fn install(world: &LinkedWorld) -> Self {
        let answers = report_dir();
        world.sandbox.stand_in(
            "gh",
            &format!(
                "#!/bin/sh\n\
                 answer='{}'/\"${{3##*/}}\"\n\
                 [ -e \"$answer\" ] || exit 1\n\
                 read -r line <\"$answer\"\n\
                 printf '%s' \"$line\"\n",
                path_arg(answers.path())
            ),
        );
        Self { answers }
    }

    fn answers(&self, number: u32, answer: &Value) {
        fs::write(
            self.answers.path().join(number.to_string()),
            format!("{answer}\n"),
        )
        .expect("an answer");
    }
}

fn launch(world: &LinkedWorld, location: Location) -> HookedSession<'_> {
    let session = HookedSession::launch(world, "api", location);
    session.start();
    session.fire(hook_sample("UserPromptSubmit--plain"));
    session
}

fn item_ids(world: &LinkedWorld, session: &HookedSession<'_>) -> Vec<String> {
    world.board.page_session(&session.sid)["items"]
        .as_array()
        .expect("the items")
        .iter()
        .map(|item| item["id"].as_str().expect("an id").to_owned())
        .collect()
}

fn item(world: &LinkedWorld, session: &HookedSession<'_>, number: u32) -> Value {
    world.board.page_item(&session.sid, &automatic_id(number))
}

/// The item of pull request `number` once it has the state `pr_state`.
fn item_in_state(
    world: &LinkedWorld,
    session: &HookedSession<'_>,
    number: u32,
    pr_state: &str,
) -> Value {
    wait_until(
        || item(world, session, number)["prState"] == pr_state,
        PATIENCE,
        &format!("pull request {number} to be {pr_state}"),
    );
    item(world, session, number)
}

#[track_caller]
fn assert_listed_without_a_state(listed: &Value, number: u32) {
    assert_eq!(listed["kind"], "pr", "{listed}");
    assert_eq!(listed["status"], "open", "{listed}");
    assert_eq!(listed["url"], url(number), "{listed}");
    assert_eq!(listed["repo"], "example-owner/example-repo", "{listed}");
    assert_eq!(listed["number"], number, "{listed}");
    for read in ["prState", "checks", "prStateRead"] {
        assert!(listed.get(read).is_none(), "{listed}");
    }
}

/// The session lists a pull request as the board instruction tells it to.
fn list_itself(world: &LinkedWorld, session: &HookedSession<'_>, item_id: &str, number: u32) {
    let item = json!({"kind": "pr", "url": url(number)}).to_string();
    let written = world
        .board
        .sb_with(&["item", "--session", &session.sid, item_id], &item, &[]);
    assert!(written.success(), "{written:?}");
}

/// A successful call of the script `create-pr`, which Claude Code knows nothing about.
fn script_call() -> Value {
    let mut input = hook_sample("PostToolUse--gh-pr-create");
    input["tool_input"]["command"] = json!("/home/user/scripts/create-pr --draft");
    let response = input["tool_response"].as_object_mut().expect("a response");
    response.remove("gitOperation");
    response.insert(
        "stdout".to_owned(),
        json!(format!("Opening a draft\n{}\n", url(FIRST))),
    );
    input
}

fn pull_requests_of_gh_pr_create_list_and_close_themselves(location: Location) {
    let world = hooked_world();
    let gh = Gh::install(&world);
    let session = launch(&world, location);

    gh.answers(
        FIRST,
        &json!({
            "state": "OPEN",
            "reviewDecision": "APPROVED",
            "statusCheckRollup": [{"status": "COMPLETED", "conclusion": "SUCCESS"}],
        }),
    );
    session.fire(hook_sample("PostToolUse--gh-pr-create"));
    assert_eq!(item_ids(&world, &session), [automatic_id(FIRST)]);
    let first = item_in_state(&world, &session, FIRST, "approved");
    assert_eq!(first["status"], "open", "{first}");
    assert_eq!(first["checks"], "passing", "{first}");
    assert_eq!(first["url"], url(FIRST), "{first}");

    gh.answers(FIRST, &json!({"state": "MERGED"}));
    gh.answers(SUBAGENTS, &json!({"state": "OPEN", "isDraft": true}));
    session.fire(hook_sample("PostToolUse--gh-pr-create--subagent"));
    let merged = item_in_state(&world, &session, FIRST, "merged");
    assert_eq!(merged["status"], "done", "{merged}");
    assert_eq!(merged["note"], "Merged on GitHub.", "{merged}");
    assert!(merged["resolvedAt"].is_string(), "{merged}");
    let draft = item_in_state(&world, &session, SUBAGENTS, "draft");
    assert_eq!(draft["status"], "open", "{draft}");

    session.fire(hook_sample("PostToolUse--gh-pr-create"));
    assert_eq!(
        item_ids(&world, &session),
        [automatic_id(FIRST), automatic_id(SUBAGENTS)]
    );
    session.quit();
}

#[test]
fn a_host_sessions_pull_requests_list_and_close_themselves() {
    pull_requests_of_gh_pr_create_list_and_close_themselves(Location::Host);
}

#[test]
fn a_cage_sessions_pull_requests_list_and_close_themselves() {
    pull_requests_of_gh_pr_create_list_and_close_themselves(Location::Cage);
}

fn a_script_lists_its_pull_request_only_when_the_setting_names_it(location: Location) {
    let world = hooked_world();
    let gh = Gh::install(&world);
    gh.answers(FIRST, &json!({"state": "OPEN"}));
    let unnamed = HookedSession::launch(&world, "unnamed", location);
    unnamed.start();
    unnamed.fire(script_call());
    assert_eq!(item_ids(&world, &unnamed), [""; 0]);
    unnamed.quit();

    world
        .sandbox
        .write_env_file("AGENT_BOARD_PR_COMMANDS=Bash(*/create-pr *)\n");
    let session = launch(&world, location);
    session.fire(script_call());

    assert_eq!(item_ids(&world, &session), [automatic_id(FIRST)]);
    let listed = item_in_state(&world, &session, FIRST, "open");
    assert_eq!(listed["url"], url(FIRST), "{listed}");
    session.quit();
}

#[test]
fn a_named_script_of_a_host_session_lists_its_pull_request() {
    a_script_lists_its_pull_request_only_when_the_setting_names_it(Location::Host);
}

#[test]
fn a_named_script_of_a_cage_session_lists_its_pull_request() {
    a_script_lists_its_pull_request_only_when_the_setting_names_it(Location::Cage);
}

#[test]
fn a_pull_request_the_session_lists_itself_has_one_item() {
    let world = hooked_world();
    let session = launch(&world, Location::Host);

    session.fire(hook_sample("PostToolUse--gh-pr-create"));
    assert_eq!(item_ids(&world, &session), [automatic_id(FIRST)]);
    list_itself(&world, &session, "pr-wombat", FIRST);
    assert_eq!(item_ids(&world, &session), ["pr-wombat"]);

    session.fire(hook_sample("PostToolUse--gh-pr-create"));
    assert_eq!(item_ids(&world, &session), ["pr-wombat"]);
    session.quit();
}

#[test]
fn a_pull_request_found_open_already_is_listed_once() {
    let world = hooked_world();
    let session = launch(&world, Location::Host);
    let refused = hook_sample("PostToolUseFailure--gh-pr-create-exists");

    session.fire(refused.clone());
    session.fire(refused.clone());
    assert_eq!(item_ids(&world, &session), [automatic_id(EXISTING)]);

    list_itself(&world, &session, "pr-wombat", EXISTING);
    session.fire(refused);
    assert_eq!(item_ids(&world, &session), ["pr-wombat"]);
    session.quit();
}

/// A `PATH` for the server that holds no `gh` at all: what its launcher needs and nothing else.
fn path_without_gh() -> TempDir {
    let directory = report_dir();
    link_launcher_tools(directory.path());
    directory
}

fn server_logged(world: &LinkedWorld, text: &str) {
    wait_until(
        || world.board.server_log().contains(text),
        PATIENCE,
        &format!("the server to log {text:?}"),
    );
}

#[test]
fn without_gh_pull_requests_are_listed_without_a_state() {
    let tools = path_without_gh();
    let path: &Path = tools.path();
    let world = hooked_world_with(&[("PATH", path_arg(path))]);
    let session = launch(&world, Location::Host);

    for (sample, number) in [
        ("PostToolUse--gh-pr-create", FIRST),
        ("PostToolUse--gh-pr-create--subagent", SUBAGENTS),
    ] {
        session.fire(hook_sample(sample));
        server_logged(
            &world,
            &format!(
                "cannot read {} from GitHub: gh could not be started",
                url(number)
            ),
        );
        assert_listed_without_a_state(&item(&world, &session, number), number);
    }

    session.fire(hook_sample("Stop--plain"));
    let shown = world.board.page_session(&session.sid);
    assert_eq!(shown["derivedState"]["reason"], "finished", "{shown}");
    list_itself(&world, &session, "pr-wombat", FIRST);
    assert_eq!(
        item_ids(&world, &session),
        [automatic_id(SUBAGENTS), "pr-wombat".to_owned()]
    );
    session.quit();
}
