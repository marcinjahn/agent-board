//! Typed delivery end to end: what the user hands back on a real board server reaches the program
//! of a real session host, and the mark the program's hook reports closes the item.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::thread;
use std::time::Duration;

use crate::pty::{
    ControlView, HookedSession, LinkedWorld, Location, PATIENCE, Peer, Terminal, hook_sample,
    hooked_world, wait_until,
};
use board_session_host::Size;
use board_session_host::protocol::{Role, SessionInfo};
use serde_json::{Value, json};

/// How long a test waits to see that nothing happens.
const QUIET: Duration = Duration::from_millis(500);
/// How long before now an unconfirmed message was sent, in seconds.
const LONG_AGO: f64 = 60.0;

fn launched(world: &LinkedWorld, location: Location) -> HookedSession<'_> {
    let session = HookedSession::launch(world, "work", location);
    session.start();
    session
}

fn add(world: &LinkedWorld, sid: &str, item: &str, kind: &str) {
    world.board.item(
        sid,
        item,
        &json!({"kind": kind, "status": "open", "title": format!("The {item}")}),
    );
}

/// Adds the decision `item` and answers it. Returns the message that gives the session `answer`.
fn answer(world: &LinkedWorld, sid: &str, item: &str, answer: &str) -> String {
    add(world, sid, item, "decision");
    answer_again(world, sid, item, answer)
}

/// Answers the decision `item` that is on the board. Returns the message.
fn answer_again(world: &LinkedWorld, sid: &str, item: &str, answer: &str) -> String {
    world.board.hand_back(sid, item, &json!({"answer": answer}));
    let mark = mark(sid, &reference(world, sid, item));
    format!("Board: my answer to \"The {item}\" (item {item}): {answer} {mark}")
}

/// The number of the input that `item` holds.
fn reference(world: &LinkedWorld, sid: &str, item: &str) -> Value {
    world.board.page_item(sid, item)["user"]["seq"].take()
}

fn mark(sid: &str, reference: &Value) -> String {
    format!("[[board:{}-{reference}]]", &sid[..8])
}

fn assert_open(world: &LinkedWorld, sid: &str, item: &str) {
    let shown = world.board.page_item(sid, item);
    assert_eq!(shown["status"], "open", "{shown}");
}

fn assert_delivered(world: &LinkedWorld, sid: &str, item: &str) {
    let shown = world.board.page_item(sid, item);
    assert_eq!(shown["typed"], "delivered", "{shown}");
    assert_eq!(shown["status"], "done", "{shown}");
    assert!(shown["resolvedAt"].is_string(), "{shown}");
}

fn until_shown_as(world: &LinkedWorld, sid: &str, item: &str, typed: &str) {
    wait_until(
        || world.board.page_item(sid, item)["typed"] == typed,
        PATIENCE,
        &format!("{item} to be {typed}"),
    );
}

/// Changes the stored board of the session while its server is stopped.
fn rewrite_board(world: &LinkedWorld, sid: &str, change: impl FnOnce(&mut Value)) {
    let file = world.board.board_file(sid);
    let mut board: Value =
        serde_json::from_slice(&fs::read(&file).expect("the stored board")).expect("JSON");
    change(&mut board);
    fs::write(&file, board.to_string()).expect("the board is stored");
}

/// Restarts the server with the message of `item` sent so long ago that it is unconfirmed.
fn let_the_confirmation_time_pass(world: &LinkedWorld, sid: &str, item: &str) {
    world.board.stop_serving();
    rewrite_board(world, sid, |board| {
        let sent = &mut board["deliveries"][item]["typedAt"];
        *sent = json!(sent.as_f64().expect("the time of the send") - LONG_AGO);
    });
    world.board.start_serving();
    assert_eq!(world.board.page_item(sid, item)["typed"], "unconfirmed");
}

/// Asks for the message of `item` to be sent again. Returns the status of the reply.
fn send_again(world: &LinkedWorld, sid: &str, item: &str) -> u16 {
    let path = format!("/api/sessions/{sid}/items/{item}/user");
    let reply = world
        .board
        .http("POST", &path, Some(&json!({"sendAgain": true})));
    reply.expect("the server answers").0
}

fn session_info(world: &LinkedWorld) -> SessionInfo {
    Peer::connect(&world.sandbox, "work", Role::Listing).info()
}

/// A page that holds the prompt of `session` and has typed `draft` there.
fn page_with_draft(world: &LinkedWorld, session: &HookedSession<'_>, draft: &str) -> ControlView {
    let mut page = ControlView::connect(world.board.port, &session.sid);
    page.wait_for(|frame| frame.is("responder"));
    page.send_hold_prompt();
    page.send_input(draft.as_bytes());
    session.expect_typed(draft);
    page
}

mod a_hand_back {
    use super::*;

    #[test]
    fn is_typed_as_one_prompt_whose_mark_closes_the_item() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let sid = session.sid.as_str();
        let user = |item: &str, input: Value| {
            world.board.hand_back(sid, item, &input);
        };
        let agent = |item: &str, note: &[&str]| {
            world
                .board
                .sb_ok(&[&["done", "--session", sid, item], note].concat());
        };
        for (item, kind) in [
            ("choice", "decision"),
            ("list", "decision"),
            ("login", "action"),
            ("cleanup", "action"),
            ("backup", "action"),
        ] {
            add(&world, sid, item, kind);
        }

        for (item, hand_back, text) in [
            (
                "choice",
                &(|| user("choice", json!({"answer": "A"}))) as &dyn Fn(),
                "Board: my answer to \"The choice\" (item choice): A",
            ),
            (
                "list",
                &|| user("list", json!({"answer": "first\n\n  second\tcolumn\nżółw"})),
                "Board: my answer to \"The list\" (item list): first\n\n  second\tcolumn\nżółw",
            ),
            (
                "login",
                &|| user("login", json!({"done": true})),
                "Board: I have done \"The login\" (item login).",
            ),
            (
                "cleanup",
                &|| agent("cleanup", &["removed 3 files"]),
                "Board: an agent marked \"The cleanup\" (item cleanup) as done: removed 3 files",
            ),
            (
                "backup",
                &|| agent("backup", &[]),
                "Board: an agent marked \"The backup\" (item backup) as done.",
            ),
        ] {
            hand_back();

            let prompt = session.next_prompt();
            let mark = mark(sid, &reference(&world, sid, item));
            assert_eq!(prompt, format!("{text} {mark}"));
            assert_eq!(world.board.page_item(sid, item)["typed"], "sending");
            session.submit(&prompt);
            assert_delivered(&world, sid, item);
        }
        session.assert_nothing_more_typed();
        session.quit();
    }

    #[test]
    fn is_delivered_whatever_the_session_is_doing() {
        let world = hooked_world();
        let session = HookedSession::launch(&world, "work", Location::Host);
        session.start();
        for (item, sample, state) in [
            ("at-the-start", None, Some("your_turn")),
            ("on-your-turn", Some("Stop--plain"), Some("your_turn")),
            ("at-work", Some("UserPromptSubmit--plain"), Some("working")),
            (
                "at-a-question",
                Some("PreToolUse--ask-user-question"),
                Some("blocked"),
            ),
        ] {
            if let Some(sample) = sample {
                session.fire(hook_sample(sample));
            }
            let shown = world.board.page_session(&session.sid);
            assert_eq!(shown["derivedState"]["state"].as_str(), state, "{item}");

            let message = answer(&world, &session.sid, item, "A");

            assert_eq!(session.next_prompt(), message);
            session.submit(&message);
            assert_delivered(&world, &session.sid, item);
        }
        session.quit();
    }

    #[test]
    fn is_delivered_to_a_session_in_a_cage() {
        let world = hooked_world();
        let session = launched(&world, Location::Cage);

        let message = answer(&world, &session.sid, "choice", "A");

        assert_eq!(session.next_prompt(), message);
        session.submit(&message);
        assert_delivered(&world, &session.sid, "choice");
        session.quit_and_leave_the_lifeline_to_notice();
    }

    #[test]
    fn is_delivered_when_it_joined_a_draft() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);

        let message = answer(&world, &session.sid, "choice", "A");

        assert_eq!(session.next_prompt(), message);
        session.submit(&format!("and also {message}"));
        assert_delivered(&world, &session.sid, "choice");
        session.quit();
    }

    #[test]
    fn leaves_the_size_its_owner_and_the_viewers_as_they_are() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let seen = || {
            let info = session_info(&world);
            (info.size, info.size_owner, info.viewers)
        };
        let deliver = |item: &str| {
            let message = answer(&world, &session.sid, item, "A");
            assert_eq!(session.next_prompt(), message);
            session.submit(&message);
        };
        let desk_size = Size {
            cols: 101,
            rows: 31,
        };
        let desk = Terminal::new(desk_size);
        let _attached = world.sandbox.attach(&desk, "work");
        desk.write(b"k");
        session.expect_typed("k");
        wait_until(|| seen().0 == desk_size, PATIENCE, "the desk's size");

        let before = seen();
        deliver("at-the-desk");
        assert_eq!(seen(), before);

        let mut page = ControlView::connect(world.board.port, &session.sid);
        page.wait_for(|frame| frame.is("responder"));
        page.send_fit(90, 20);
        page.wait_for(|frame| frame.is_size(90, 20));
        while page.next(QUIET).is_some() {}

        let before = seen();
        assert_eq!(before.0, Size { cols: 90, rows: 20 });
        deliver("on-the-page");
        assert_eq!(seen(), before);
        while let Some(frame) = page.next(QUIET) {
            assert!(!frame.is("size") && !frame.is("responder"), "{frame}");
        }
    }

    #[test]
    fn is_typed_in_the_order_the_user_gave_it() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let items = ["first", "second", "third"];

        let messages = items.map(|item| answer(&world, &session.sid, item, "A"));

        assert_eq!(items.map(|_| session.next_prompt()), messages);
        assert_eq!(world.board.events(Some("typed_sent")).len(), 3);
        assert_eq!(world.board.events(Some("typed_failed")).len(), 0);
        session.quit();
    }

    #[test]
    fn answered_with_a_note_is_typed_again_only_when_the_user_changes_it() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let first = answer(&world, &session.sid, "choice", "A");
        assert_eq!(session.next_prompt(), first);

        world
            .board
            .item(&session.sid, "choice", &json!({"note": "A does not fit"}));
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();

        let second = answer_again(&world, &session.sid, "choice", "B");
        assert_eq!(session.next_prompt(), second);
        session.quit();
    }

    #[test]
    fn on_a_closed_item_or_that_unchecks_an_action_is_not_typed() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let sid = session.sid.as_str();
        add(&world, sid, "closed", "action");
        add(&world, sid, "unchecked", "action");
        world.board.item(sid, "closed", &json!({"status": "done"}));

        world.board.hand_back(sid, "closed", &json!({"done": true}));
        world
            .board
            .hand_back(sid, "unchecked", &json!({"done": false}));

        thread::sleep(QUIET);
        session.assert_nothing_more_typed();
        session.quit();
    }
}

#[test]
fn a_forced_pause_is_typed_as_one_prompt_and_presses_no_other_key() {
    let world = hooked_world();
    let session = launched(&world, Location::Host);
    let path = format!("/api/sessions/{}/pause", session.sid);

    let reply = world
        .board
        .http("POST", &path, Some(&json!({"force": true})));

    assert_eq!(reply.expect("the server answers").0, 200);
    let prompt = session.next_prompt();
    assert!(prompt.starts_with("Board: pause now. "), "{prompt}");
    session.submit(&prompt);
    thread::sleep(QUIET);
    session.assert_nothing_more_typed();
    session.quit();
}

#[test]
fn a_paused_session_resumed_by_hand_stays_paused_and_silenced_until_the_user_resumes_it() {
    let world = hooked_world();
    let session = launched(&world, Location::Host);
    let sid = session.sid.clone();
    let press = |what: &str, body: &Value| {
        let path = format!("/api/sessions/{sid}/{what}");
        let reply = world.board.http("POST", &path, Some(body));
        assert_eq!(reply.expect("the server answers").0, 200, "{what}");
    };
    press("silenced", &json!({"silenced": true}));
    press("pause", &json!({"force": false}));
    session.submit(&session.next_prompt());
    session.quit();

    let args = ["--resume", sid.as_str()];
    let resumed = HookedSession::launch_with(&world, "again", Location::Host, &args);
    resumed.fire(hook_sample("SessionStart--resume"));
    resumed.wait_for_lifeline();

    thread::sleep(QUIET);
    resumed.assert_nothing_more_typed();
    let shown = world.board.page_session(&sid);
    assert_eq!(shown["pause"]["state"], "paused", "{shown}");
    assert!(shown["silenced"].is_object(), "{shown}");
    let board = world.board.api("GET", "board", None);
    assert_eq!(board["sessions"].as_array().map(Vec::len), Some(1));

    press("resume", &json!({}));
    let prompt = resumed.next_prompt();
    assert!(prompt.starts_with("Board: resume"), "{prompt}");
    resumed.quit();
}

mod a_message_that_is_not_confirmed {
    use super::*;

    #[test]
    fn stands_as_unconfirmed_and_is_not_repeated_until_its_late_mark_closes_the_item() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let message = answer(&world, &session.sid, "choice", "A");
        assert_eq!(session.next_prompt(), message);

        let_the_confirmation_time_pass(&world, &session.sid, "choice");

        thread::sleep(QUIET);
        session.assert_nothing_more_typed();
        assert_open(&world, &session.sid, "choice");
        session.submit(&message);
        assert_delivered(&world, &session.sid, "choice");
        session.quit();
    }

    #[test]
    fn is_typed_again_when_the_user_asks_and_is_confirmed_only_once_it_is_sent() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let sid = session.sid.as_str();
        let message = answer(&world, sid, "choice", "A");
        assert_eq!(session.next_prompt(), message);
        assert_eq!(send_again(&world, sid, "choice"), 409);
        let_the_confirmation_time_pass(&world, sid, "choice");
        let mut page = page_with_draft(&world, &session, "draft");

        assert_eq!(send_again(&world, sid, "choice"), 200);
        session.submit(&message);
        assert_open(&world, sid, "choice");
        session.assert_nothing_more_typed();

        page.send_release_prompt();
        assert_eq!(session.next_prompt(), message);
        session.submit(&message);
        assert_delivered(&world, sid, "choice");
        session.quit();
    }

    #[test]
    fn leaves_the_decision_open_for_a_later_answer() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let first = answer(&world, &session.sid, "choice", "A");
        assert_eq!(session.next_prompt(), first);

        session.submit("Something else.");
        assert_open(&world, &session.sid, "choice");

        let second = answer_again(&world, &session.sid, "choice", "B");
        assert_eq!(session.next_prompt(), second);
        session.submit(&first);
        assert_open(&world, &session.sid, "choice");
        session.submit(&second);
        assert_delivered(&world, &session.sid, "choice");
        session.quit();
    }
}

#[test]
fn an_answer_to_an_ended_session_fails() {
    let world = hooked_world();
    let session = launched(&world, Location::Host);
    let sid = session.sid.clone();
    session.quit_and_leave_the_lifeline_to_notice();

    answer(&world, &sid, "choice", "A");

    until_shown_as(&world, &sid, "choice", "failed");
    assert_eq!(world.board.events(Some("typed_sent")).len(), 1);
    assert_eq!(world.board.events(Some("typed_failed")).len(), 1);
    assert_open(&world, &sid, "choice");
}

mod a_deploy_request {
    use super::*;
    use crate::common::{entry_id, pull_url};
    use board_core::config::SESSION_KEY_VARIABLE;
    use board_core::time;

    /// How long before now an unconfirmed message was sent.
    const LONG_AGO: Duration = Duration::from_secs(60);

    fn pull() -> String {
        pull_url("shop.api_x-1", 42)
    }

    fn row_id() -> String {
        entry_id(&pull())
    }

    fn launched_hub(world: &LinkedWorld) -> HookedSession<'_> {
        let session = launched(world, Location::Host);
        deployment(world, &session, "hub", &[]);
        world.board.accept_hub(&session.sid);
        session
    }

    /// Runs a verb that must succeed in the session, which holds its key. No assertion message may
    /// hold the key.
    fn deployment(world: &LinkedWorld, session: &HookedSession<'_>, verb: &str, args: &[&str]) {
        let line = ["deployment", verb, "--session", &session.sid];
        let key = session.variable(SESSION_KEY_VARIABLE);
        let output = world.board.sb_with(
            &[&line[..], args].concat(),
            "",
            &[(SESSION_KEY_VARIABLE, &key)],
        );
        assert!(output.success(), "{verb} {args:?}: {}", output.stderr);
    }

    /// Requests the deployment as the userscript does.
    fn request(world: &LinkedWorld, sid: &str) {
        let (status, placed) = world.board.request_deploy(&pull()).expect("a reply");
        assert_eq!(status, 200, "{placed}");
        assert_eq!(placed["session"], sid);
    }

    /// Takes the next prompt of the session, which must tell it of the request.
    fn next_request(world: &LinkedWorld, session: &HookedSession<'_>) -> String {
        let prompt = session.next_prompt();
        let row = world.board.page_item(&session.sid, &row_id());
        let mark = mark(&session.sid, &row["requestSeq"]);
        assert_eq!(
            prompt,
            format!(
                "Board: deploy requested: {} (deployment {}) {mark}",
                pull(),
                row_id()
            )
        );
        prompt
    }

    /// Sets the time of the only send in the stored queue back, while the server is stopped.
    fn let_the_confirmation_time_pass(world: &LinkedWorld) {
        let file = world.board.home().join("private/deploy-queue.json");
        let mut stored: Value =
            serde_json::from_slice(&fs::read(&file).expect("the stored queue")).expect("JSON");
        let sent = &mut stored["queue"]["entries"][0]["lines"][0]["sentAt"];
        let at = time::parse(sent.as_str().expect("the time of the send")).expect("a time");
        *sent = json!(time::format_millis(at - LONG_AGO));
        fs::write(&file, stored.to_string()).expect("the queue is stored");
    }

    #[test]
    fn is_typed_as_one_prompt_whose_mark_leaves_the_row_open() {
        let world = hooked_world();
        let session = launched_hub(&world);

        request(&world, &session.sid);

        let message = next_request(&world, &session);
        session.submit(&message);
        let row = &row_id();
        let shown = world.board.page_item(&session.sid, row);
        assert_eq!(shown["typed"], "delivered", "{shown}");
        assert_eq!(shown["deployState"], "requested", "{shown}");
        assert_open(&world, &session.sid, row);

        deployment(&world, &session, "state", &[row, "deploying"]);
        request(&world, &session.sid);
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();
        session.quit();
    }

    #[test]
    fn that_is_not_confirmed_is_typed_again_only_when_the_user_asks() {
        let world = hooked_world();
        let session = launched_hub(&world);
        request(&world, &session.sid);
        let message = next_request(&world, &session);

        world.board.stop_serving();
        let_the_confirmation_time_pass(&world);
        world.board.start_serving();
        until_shown_as(&world, &session.sid, &row_id(), "unconfirmed");
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();

        let path = format!("deploys/{}/resend", row_id());
        world.board.api("POST", &path, Some(&json!({})));
        assert_eq!(session.next_prompt(), message);
        session.quit();
    }

    #[test]
    fn that_waited_when_the_server_stopped_is_typed_by_the_next() {
        let world = hooked_world();
        let session = launched_hub(&world);
        let _page = page_with_draft(&world, &session, "draft");
        request(&world, &session.sid);
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();

        world.board.stop_serving();
        world.board.start_serving();

        next_request(&world, &session);
        session.quit();
    }
}

mod a_server_that_restarts {
    use super::*;

    #[test]
    fn types_an_answer_that_was_not_sent_and_none_that_was() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let sent = answer(&world, &session.sid, "sent", "A");
        assert_eq!(session.next_prompt(), sent);
        let _page = page_with_draft(&world, &session, "draft");
        let waiting = answer(&world, &session.sid, "waiting", "A");
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();

        world.board.stop_serving();
        session.assert_nothing_more_typed();
        world.board.start_serving();
        assert_eq!(session.next_prompt(), waiting);

        world.board.stop_serving();
        world.board.start_serving();
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();
        session.quit();
    }
}

mod the_prompt_a_page_holds {
    use super::*;

    const PATH_PASTE: &str = "\u{1b}[200~/tmp/picture.png\u{1b}[201~";

    #[test]
    fn takes_an_answer_only_after_the_message_of_the_page() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let mut page = ControlView::connect(world.board.port, &session.sid);
        page.wait_for(|frame| frame.is("responder"));
        for round in 0..20 {
            page.send_hold_prompt();
            page.send_input(PATH_PASTE.as_bytes());
            session.expect_typed(PATH_PASTE);
            let answer = answer(&world, &session.sid, &format!("choice-{round}"), "A");
            if round == 0 {
                thread::sleep(QUIET);
            }
            session.assert_nothing_more_typed();

            page.send_message("Look at this picture.");
            page.send_release_prompt();

            assert_eq!(session.next_prompt(), "Look at this picture.");
            assert_eq!(session.next_prompt(), answer);
        }
        session.assert_nothing_more_typed();
        session.quit();
    }

    #[test]
    fn takes_an_answer_only_after_all_the_page_sent_however_much_is_unread() {
        const FRAMES: usize = 400;
        /// How long typing them may take on a machine that is busy with other work.
        const BACKLOG_PATIENCE: Duration = Duration::from_secs(40);
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let mut page = page_with_draft(&world, &session, PATH_PASTE);
        page.discard_from_now_on();
        session.print_without_pause();
        let answer = answer(&world, &session.sid, "choice", "A");
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();
        let backlog: Vec<String> = (0..FRAMES).map(|frame| format!("{frame} ")).collect();

        for input in &backlog {
            page.send_input(input.as_bytes());
        }
        page.send_message("Look at this picture.");
        page.send_release_prompt();

        session.expect_typed_within(&backlog.concat(), BACKLOG_PATIENCE);
        assert_eq!(session.next_prompt(), "Look at this picture.");
        assert_eq!(session.next_prompt(), answer);
        session.assert_nothing_more_typed();
        session.quit();
    }

    #[test]
    fn takes_an_answer_only_after_all_a_page_sent_that_closed_at_once() {
        const FRAMES: usize = 460;
        const LARGE_EVERY: usize = 8;
        const LARGE_BYTES: usize = 4096;
        /// How long the session host still reads nothing after the page went, so that by then only a
        /// part of the input is written to it.
        const HOST_PAUSE: Duration = Duration::from_millis(1500);
        /// Longer than the server waits for the session host, so that a failure tells how much
        /// input was lost.
        const BACKLOG_PATIENCE: Duration = Duration::from_secs(65);
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let mut page = page_with_draft(&world, &session, PATH_PASTE);
        page.discard_from_now_on();
        session.print_without_pause();
        let answer = answer(&world, &session.sid, "choice", "A");
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();
        let backlog: Vec<String> = (0..FRAMES)
            .map(|frame| {
                let small = format!("{frame} ");
                if frame % LARGE_EVERY == 0 {
                    small.repeat(LARGE_BYTES / small.len())
                } else {
                    small
                }
            })
            .collect();

        session.while_silent(|| {
            for input in &backlog {
                page.send_input(input.as_bytes());
            }
            page.send_message("Look at this picture.");
            page.send_close();
            thread::sleep(HOST_PAUSE);
        });

        session.expect_typed_within(&backlog.concat(), BACKLOG_PATIENCE);
        assert_eq!(session.next_prompt(), "Look at this picture.");
        assert_eq!(session.next_prompt(), answer);
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();
        session.quit();
    }

    #[test]
    fn takes_an_answer_once_the_page_is_gone() {
        let world = hooked_world();
        let session = launched(&world, Location::Host);
        let page = page_with_draft(&world, &session, PATH_PASTE);
        let answer = answer(&world, &session.sid, "choice", "A");
        thread::sleep(QUIET);
        session.assert_nothing_more_typed();

        drop(page);

        assert_eq!(session.next_prompt(), answer);
        session.quit();
    }
}

#[test]
fn closing_a_decision_tells_the_program_nothing() {
    let world = hooked_world();
    let session = launched(&world, Location::Host);
    let sid = session.sid.as_str();
    add(&world, sid, "choice", "decision");

    world
        .board
        .hand_back(sid, "choice", &json!({"close": true}));

    let shown = world.board.page_item(sid, "choice");
    assert_eq!(shown["status"], "done", "{shown}");
    assert_eq!(shown["note"], "closed by the user", "{shown}");
    assert_eq!(shown.get("user"), None, "{shown}");
    thread::sleep(QUIET);
    session.assert_nothing_more_typed();
    session.quit();
}

#[test]
fn a_cleared_session_takes_answers_on_its_new_board_and_only_marks_of_that_board() {
    let world = hooked_world();
    let mut session = launched(&world, Location::Host);
    let old = answer(&world, &session.sid, "old", "A");
    assert_eq!(session.next_prompt(), old);
    session.fire(hook_sample("SessionEnd--clear"));
    let old_sid = std::mem::replace(
        &mut session.sid,
        "7c1f4e2a-5b8d-4f30-9a6e-1d2c3b4a5f60".to_owned(),
    );
    session.fire(hook_sample("SessionStart--clear"));

    let message = answer(&world, &session.sid, "choice", "A");
    assert_eq!(session.next_prompt(), message);

    let reference = reference(&world, &session.sid, "choice");
    session.submit(&mark(&old_sid, &reference));
    session.submit(&old);
    assert_open(&world, &session.sid, "choice");
    session.submit(&message);
    assert_delivered(&world, &session.sid, "choice");
    session.quit();
}
