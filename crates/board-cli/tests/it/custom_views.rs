//! The custom views of a session end to end: a deploy hub that works on the deploy queue with the
//! `deployment` verbs, the refusal of one that writes its rows as items, and the board files they
//! leave.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;

use crate::common::{Board, Output, REPORT_TIMEOUT, wait_until};
use crate::pty::{HookedSession, LinkedWorld, Location, hook_sample, hooked_world_with};
use board_core::config::SESSION_KEY_VARIABLE;
use serde_json::{Value, json};

const OWNERS: (&str, &str) = ("AGENT_BOARD_DEPLOY_OWNERS", "example-org");
const PULL: &str = "https://github.com/example-org/shop/pull/42";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";
const ROW: &str = "deploy-example-org-shop-42";

/// The deploy hub `sid`, whose programs hold its session key. No assertion message may hold the
/// key.
struct Hub<'a> {
    board: &'a Board,
    sid: &'a str,
    key: String,
}

impl<'a> Hub<'a> {
    /// The hub that [`Board::make_hub`] makes of `sid`.
    fn made(board: &'a Board, sid: &'a str) -> Self {
        board.make_hub(sid);
        let key = board.key_of(sid);
        Self { board, sid, key }
    }

    fn of(world: &'a LinkedWorld, session: &'a HookedSession<'_>) -> Self {
        Self {
            board: &world.board,
            sid: &session.sid,
            key: session.variable(SESSION_KEY_VARIABLE),
        }
    }

    /// Runs `verb` with the options and values that follow it.
    fn run(&self, verb: &str, args: &[&str]) -> Output {
        let verb = ["deployment", verb, "--session", self.sid];
        let key = (SESSION_KEY_VARIABLE, self.key.as_str());
        self.board.sb_with(&[&verb[..], args].concat(), "", &[key])
    }

    /// Runs a verb that must succeed in silence.
    fn silent(&self, verb: &str, args: &[&str]) {
        assert_eq!(self.run(verb, args), Output::of(0, ""), "{verb} {args:?}");
    }

    fn add(&self) {
        assert_eq!(
            self.run("add", &[PULL]),
            Output::of(0, &format!("{ROW}\n"))
        );
    }
}

fn stored_board(board: &Board, sid: &str) -> Value {
    let file = fs::read(board.board_file(sid)).expect("the board file");
    serde_json::from_slice(&file).expect("a JSON board")
}

fn stored_queue(board: &Board) -> Vec<u8> {
    let file = board.home().join("private/deploy-queue.json");
    fs::read(file).expect("the file of the deploy queue")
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
        Hub::of(world, &session).silent("hub", &[]);
        world.board.accept_hub(&session.sid);
        session
    }

    /// Requests the deployment, and takes the message that tells the hub `sid` so as its prompt.
    fn request_typed_into(world: &LinkedWorld, session: &HookedSession<'_>) {
        let sid = &session.sid;

        let placed = requested(&world.board);

        assert_eq!(placed["session"], sid.as_str(), "{placed}");
        assert_eq!(placed["item"]["pending"], true, "{placed}");
        assert_eq!(placed["item"].get("typed"), None, "{placed}");
        let message = session.next_prompt();
        let typed = world.board.page_item(sid, ROW);
        assert_eq!(
            message,
            format!(
                "Board: deploy requested: {PULL} (deployment {ROW}) [[board:{}-{}]]",
                &sid[..8],
                typed["requestSeq"]
            )
        );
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
        let hub = Hub::of(&world, &session);
        request_typed_into(&world, &session);

        hub.add();
        let taken_over = board.page_item(sid, ROW);
        assert_eq!(taken_over["deployState"], "queued", "{taken_over}");
        assert_eq!(taken_over.get("note"), None, "{taken_over}");

        hub.silent("state", &[ROW, "merging"]);
        hub.silent("state", &[ROW, "deploying"]);
        hub.silent("run", &[ROW, RUN, "running", "--label", "Deploy"]);
        assert_eq!(
            hub.run("list", &[]),
            Output::of(0, &format!("{ROW}\tdeploying\t0/1\tshop#42\t\n"))
        );
        hub.silent("run", &[ROW, RUN, "succeeded"]);
        hub.silent("state", &[ROW, "succeeded", "--note", "Live"]);

        let finished = board.page_item(sid, ROW);
        assert_eq!(finished["status"], "done", "{finished}");
        assert_eq!(
            finished["runs"],
            json!([{"url": RUN, "label": "Deploy", "state": "succeeded"}])
        );
        assert_eq!(hub.run("list", &[]), Output::of(0, ""));
        assert_eq!(
            hub.run("list", &["--all"]),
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
        Hub::of(&world, &session).add();
        session.quit();
    }

    /// A subagent is told no more than the session's id and the row's. The session key is in its
    /// environment, as in that of every program the session starts.
    fn report_as_subagent(hub: &Hub<'_>, row: &str) {
        let sid = hub.sid;
        let key = [(SESSION_KEY_VARIABLE, hub.key.as_str())];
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
            assert_eq!(hub.board.sb_detached(args, "", &key), Output::of(0, ""));
        }
    }

    #[test]
    fn hands_a_row_to_a_subagent_that_writes_it_from_a_process_of_its_own() {
        let board = Board::serving();
        let hub = Hub::made(&board, "hub");
        hub.add();

        report_as_subagent(&hub, ROW);

        assert_eq!(
            hub.run("list", &[]),
            Output::of(
                0,
                &format!("{ROW}\tdeploying\t0/1\tshop#42\tWaits for an approval\n")
            )
        );
    }
}

#[test]
fn a_request_and_its_status_are_answered_with_the_row_the_hubs_board_shows() {
    let board = Board::serving_with(&[OWNERS]);
    board.make_hub("hub");

    let reply = requested(&board);

    let row = json!({
        "id": ROW, "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42",
        "url": PULL, "runs": [], "order": 1, "status": "open", "deployState": "requested",
        "createdAt": "<time>", "requestedAt": "<time>", "updatedAt": "<time>",
        "seq": "<number>", "pending": true,
    });
    assert_eq!(
        settled(reply),
        json!({"item": row, "session": "hub", "hubListening": true})
    );
    board.wait_for_events("typed_sent", 1, REPORT_TIMEOUT);

    board.deployment_state("hub", ROW, "deploying");

    let under_way = board.page_item("hub", ROW);
    assert_eq!(under_way["deployState"], "deploying", "{under_way}");
    assert_eq!(under_way["typed"], "delivered", "{under_way}");
    let stored = stored_queue(&board);
    let answer = json!({
        "item": settled(under_way),
        "session": "hub",
        "hubListening": true,
    });
    assert_eq!(settled(requested(&board)), answer);
    let (status, read) = board
        .http("GET", &format!("/api/deploy-requests?url={PULL}"), None)
        .expect("a reply");
    assert_eq!(status, 200);
    assert_eq!(settled(read), answer);
    assert!(stored_queue(&board) == stored, "the queue was written");
}

#[test]
fn a_row_written_as_an_item_is_refused_with_the_command_that_writes_it() {
    let board = Board::serving();
    Hub::made(&board, "hub").add();
    let before = (stored_board(&board, "hub"), stored_queue(&board));

    for (item, fields) in [
        ("deploy-example-org-shop-43", json!({"kind": "deploy"})),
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
    assert_eq!(stored_board(&board, "hub"), before.0);
    assert!(stored_queue(&board) == before.1, "the queue was written");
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
    Hub::made(&board, "both").add();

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
        Hub::made(&board, "hub").add();

        let stored = stored_board(&board, "hub");

        assert_eq!(stored["version"], VERSION, "{stored}");
        assert_eq!(stored["session"]["views"], json!(["deployments"]));
        assert_eq!(stored["items"], json!({}), "a row is in the queue alone");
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
