//! The custom views of a session end to end: a deploy hub that keeps its rows with the
//! `deployment` verbs, the refusal of one that writes them as items, and the board files they
//! leave.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;

use crate::common::{Board, Output, REPORT_TIMEOUT, wait_until};
use crate::pty::{HookedSession, LinkedWorld, Location, hook_sample, hooked_world_with};
use serde_json::{Value, json};

const OWNERS: (&str, &str) = ("AGENT_BOARD_DEPLOY_OWNERS", "example-org");
const PULL: &str = "https://github.com/example-org/shop/pull/42";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";
const ROW: &str = "deploy-shop-42";

/// A `deployment` verb that succeeds and prints nothing.
fn deployment(board: &Board, args: &[&str]) {
    let output = board.sb(&[&["deployment"], args].concat());
    assert_eq!(output, Output::of(0, ""), "deployment {args:?}");
}

fn add(board: &Board, sid: &str) {
    let added = board.sb(&["deployment", "add", "--session", sid, PULL]);
    assert_eq!(added, Output::of(0, &format!("{ROW}\n")));
}

fn listed(board: &Board, sid: &str, all: bool) -> Output {
    let mut args = vec!["deployment", "list", "--session", sid];
    if all {
        args.push("--all");
    }
    board.sb(&args)
}

fn stored_board(board: &Board, sid: &str) -> Value {
    let file = fs::read(board.board_file(sid)).expect("the board file");
    serde_json::from_slice(&file).expect("a JSON board")
}

fn stored_row(board: &Board, sid: &str) -> Value {
    stored_board(board, sid)["items"][ROW].clone()
}

/// A row, or a reply that tells of one, with what differs from write to write replaced, so that
/// it shows which of those fields are there.
fn settled(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        for (key, field) in object {
            match key.as_str() {
                "createdAt" | "updatedAt" | "resolvedAt" | "requestedAt" => {
                    *field = json!("<time>");
                }
                "seq" | "requestSeq" => *field = json!("<number>"),
                "item" => *field = settled(field.take()),
                _ => {}
            }
        }
    }
    value
}

/// `fields` with those of `written` on top.
fn with(fields: &Value, written: &Value) -> Value {
    let mut all = fields.as_object().expect("an object").clone();
    all.extend(written.as_object().expect("an object").clone());
    Value::Object(all)
}

/// Requests the deployment as the userscript does, and returns the reply.
fn requested(board: &Board) -> Value {
    let (status, reply) = board.request_deploy(PULL).expect("a reply");
    assert_eq!(status, 200, "{reply}");
    reply
}

mod a_hub_that_uses_the_verbs {
    use super::*;

    fn launched_hub(world: &LinkedWorld) -> HookedSession<'_> {
        let session = HookedSession::launch(world, "work", Location::Host);
        session.start();
        deployment(&world.board, &["hub", "--session", &session.sid]);
        session
    }

    /// Requests the deployment, and takes the message that tells the hub `sid` so as its prompt.
    fn request_typed_into(world: &LinkedWorld, session: &HookedSession<'_>) {
        let sid = &session.sid;

        let placed = requested(&world.board);

        assert_eq!(placed["session"], sid.as_str(), "{placed}");
        assert_eq!(placed["item"]["pending"], true, "{placed}");
        assert_eq!(placed["item"].get("typed"), None, "{placed}");
        let message = format!(
            "Board: deploy requested: {PULL} (deployment {ROW}) [[board:{}-{}]]",
            &sid[..8],
            placed["item"]["requestSeq"]
        );
        assert_eq!(session.next_prompt(), message);
        session.submit(&message);
        let delivered = world.board.page_item(sid, ROW);
        assert_eq!(delivered["typed"], "delivered", "{delivered}");
        assert_eq!(delivered.get("pending"), None, "{delivered}");
        assert_eq!(delivered["status"], "open", "{delivered}");
        assert_eq!(delivered["deployState"], "requested", "{delivered}");
    }

    #[test]
    fn takes_over_a_typed_request_and_deploys_it() {
        let world = hooked_world_with(&[OWNERS]);
        let session = launched_hub(&world);
        let (board, sid) = (&world.board, session.sid.as_str());
        request_typed_into(&world, &session);

        add(board, sid);
        let taken_over = board.page_item(sid, ROW);
        assert_eq!(taken_over["deployState"], "queued", "{taken_over}");
        assert_eq!(taken_over.get("note"), None, "{taken_over}");

        deployment(board, &["state", "--session", sid, ROW, "merging"]);
        deployment(board, &["state", "--session", sid, ROW, "deploying"]);
        deployment(
            board,
            &[
                "run",
                "--session",
                sid,
                ROW,
                RUN,
                "running",
                "--label",
                "Deploy",
            ],
        );
        assert_eq!(
            listed(board, sid, false),
            Output::of(0, &format!("{ROW}\tdeploying\t0/1\tshop#42\t\n"))
        );
        deployment(board, &["run", "--session", sid, ROW, RUN, "succeeded"]);
        deployment(
            board,
            &[
                "state",
                "--session",
                sid,
                ROW,
                "succeeded",
                "--note",
                "Live",
            ],
        );

        let finished = board.page_item(sid, ROW);
        assert_eq!(finished["status"], "done", "{finished}");
        assert_eq!(
            finished["runs"],
            json!([{"url": RUN, "label": "Deploy", "state": "succeeded"}])
        );
        assert_eq!(listed(board, sid, false), Output::of(0, ""));
        assert_eq!(
            listed(board, sid, true),
            Output::of(0, &format!("{ROW}\tsucceeded\t1/1\tshop#42\tLive\n"))
        );
        session.assert_nothing_more_typed();
        session.quit();
    }

    #[test]
    fn takes_the_next_request_under_its_new_id_after_clear() {
        let world = hooked_world_with(&[OWNERS]);
        let mut session = launched_hub(&world);
        session.fire(hook_sample("SessionEnd--clear"));
        let old_sid = std::mem::replace(
            &mut session.sid,
            "7c1f4e2a-5b8d-4f30-9a6e-1d2c3b4a5f60".to_owned(),
        );

        session.fire(hook_sample("SessionStart--clear"));
        session.wait_for_lifeline();

        assert!(
            wait_until(REPORT_TIMEOUT, || {
                world.board.page_session(&session.sid)["declaredViews"] == json!(["deployments"])
            }),
            "the new session is no hub"
        );
        request_typed_into(&world, &session);
        assert_ne!(session.sid, old_sid);
        add(&world.board, &session.sid);
        session.quit();
    }

    /// A subagent is told no more than the session's id and the row's.
    fn report_as_subagent(board: &Board, sid: &str, row: &str) {
        for args in [
            ["deployment", "state", "--session", sid, row, "deploying"].as_slice(),
            &[
                "deployment",
                "run",
                "--session",
                sid,
                row,
                RUN,
                "waiting_approval",
            ],
            &[
                "deployment",
                "note",
                "--session",
                sid,
                row,
                "Waits for an approval",
            ],
        ] {
            assert_eq!(board.sb_detached(args, "", &[]), Output::of(0, ""));
        }
    }

    #[test]
    fn hands_a_row_to_a_subagent_that_writes_it_from_a_process_of_its_own() {
        let board = Board::serving();
        board.session("hub", &json!({"title": "deploy hub"}));
        deployment(&board, &["hub", "--session", "hub"]);
        add(&board, "hub");

        report_as_subagent(&board, "hub", ROW);

        assert_eq!(
            listed(&board, "hub", false),
            Output::of(
                0,
                &format!("{ROW}\tdeploying\t0/1\tshop#42\tWaits for an approval\n")
            )
        );
    }
}

#[test]
fn a_request_and_its_status_are_answered_with_the_stored_row() {
    let board = Board::serving_with(&[OWNERS]);
    board.make_hub("hub");

    let reply = requested(&board);

    let row = json!({
        "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42", "url": PULL,
        "runs": [], "order": 1, "status": "open", "deployState": "requested",
        "note": "Requested from the pull request page", "createdAt": "<time>",
        "requestedAt": "<time>",
        "updatedAt": "<time>", "requestSeq": "<number>", "seq": "<number>",
    });
    assert_eq!(settled(stored_row(&board, "hub")), row);
    assert_eq!(
        settled(reply),
        json!({
            "item": with(&row, &json!({"id": ROW, "pending": true})),
            "session": "hub",
            "hubListening": true,
        })
    );
    // The hub has no session host that could take the request, so typing it fails.
    board.wait_for_events("typed_failed", 1, REPORT_TIMEOUT);

    board.deployment_state("hub", ROW, "deploying");

    let under_way = stored_row(&board, "hub");
    assert_eq!(under_way["deployState"], "deploying", "{under_way}");
    let answer = json!({
        "item": with(&settled(under_way.clone()), &json!({"id": ROW, "typed": "delivered"})),
        "session": "hub",
        "hubListening": true,
    });
    assert_eq!(settled(requested(&board)), answer);
    let (status, read) = board
        .http("GET", &format!("/api/deploy-requests?url={PULL}"), None)
        .expect("a reply");
    assert_eq!(status, 200);
    assert_eq!(settled(read), answer);
    assert_eq!(stored_row(&board, "hub"), under_way);
}

#[test]
fn a_row_written_as_an_item_is_refused_with_the_command_that_writes_it() {
    let board = Board::serving();
    board.session("hub", &json!({"title": "deploy hub"}));
    add(&board, "hub");
    let before = stored_board(&board, "hub");

    for (item, fields) in [
        ("deploy-shop-43", json!({"kind": "deploy"})),
        (ROW, json!({"deployState": "succeeded", "status": "done"})),
    ] {
        let refused = board.sb(&["item", "--session", "hub", item, &fields.to_string()]);

        assert_eq!(refused.code, Some(1), "{refused:?}");
        assert_eq!(refused.stdout, "");
        assert!(
            refused.stderr.contains("`agent-board deployment`"),
            "{refused:?}"
        );
    }
    assert_eq!(stored_board(&board, "hub"), before);
}

#[test]
fn an_initiative_and_deployments_on_one_session_are_both_shown_in_their_order() {
    let board = Board::serving();
    let initiative = tempfile::tempdir().expect("an initiative directory");
    let phases = json!({
        "initiative": "made-up",
        "phases": [{
            "id": 1, "title": "First", "dir": "phase-1", "status": "in_progress",
            "blockedBy": [],
        }],
    });
    fs::write(initiative.path().join("PHASES.json"), phases.to_string()).expect("the phases");
    board.session("both", &json!({"title": "Plan and deploy"}));
    deployment(&board, &["hub", "--session", "both"]);
    add(&board, "both");

    let directory = initiative.path().to_str().expect("a UTF-8 path");
    assert_eq!(
        board.sb(&["initiative", "--session", "both", directory]),
        Output::of(0, "")
    );

    let both = json!(["initiative", "deployments"]);
    assert!(
        wait_until(REPORT_TIMEOUT, || board.page_session("both")["views"]
            == both),
        "{}",
        board.page_session("both")
    );
    assert_eq!(board.page_session("both")["declaredViews"], both);
}

mod a_board_file {
    use super::*;

    const VERSION: u64 = 1;

    #[test]
    fn keeps_its_version_number_when_the_views_are_written() {
        let board = Board::serving();
        board.session("hub", &json!({"title": "deploy hub"}));
        deployment(&board, &["hub", "--session", "hub"]);
        add(&board, "hub");

        let stored = stored_board(&board, "hub");

        assert_eq!(stored["version"], VERSION, "{stored}");
        assert_eq!(stored["session"]["views"], json!(["deployments"]));
    }

    #[test]
    fn without_any_field_of_the_views_is_read_as_before() {
        let board = Board::serving();
        let action = json!({
            "kind": "action", "title": "Merge #1", "status": "open", "seq": 1,
            "updatedAt": "2026-01-01T00:00:00Z",
        });
        let file = json!({
            "version": VERSION,
            "session": {"title": "Older", "state": "working"},
            "items": {"merge-pr-1": action},
        })
        .to_string();
        let path = board.board_file("older");
        fs::create_dir_all(path.parent().expect("the boards directory"))
            .expect("the boards directory");
        fs::write(&path, &file).expect("the board file");

        let shown = board.page_session("older");

        assert_eq!(shown.get("title"), None, "{shown}");
        assert_eq!(shown.get("state"), None, "{shown}");
        assert_eq!(shown.get("views"), None, "{shown}");
        assert_eq!(shown.get("declaredViews"), None, "{shown}");
        assert_eq!(
            shown["items"],
            json!([with(&action, &json!({"id": "merge-pr-1"}))])
        );
        assert_eq!(fs::read_to_string(&path).expect("the board file"), file);

        board.item("older", "merge-pr-1", &json!({"why": "It is ready"}));
        let written = stored_board(&board, "older");
        assert_eq!(written["version"], VERSION, "{written}");
        assert_eq!(written["session"].get("views"), None, "{written}");
    }
}
