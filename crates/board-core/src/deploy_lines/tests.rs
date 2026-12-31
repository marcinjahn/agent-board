use std::ops::RangeInclusive;

use serde_json::{Value, json};

use super::*;
use crate::deploy_follow::test_support::{
    BUILD, DEPLOY, GitHub, ID, LATER, MERGE, OTHER_PULL, PULL, at, follow, hub_run, job, pull, run,
};
use crate::deploy_follow::{DeployReadings, Failure, Outcome};
use crate::deploy_queue::test_support::{
    ENDED, HUB, Hub, RUNNING, accept, facts, owners, queue_with_hub, request,
};
use crate::deploy_queue::{
    Action, Call, DeploysAnswer, DueLine, HubFacts, LineState, ShownKind, Waits,
};
use crate::deployments::RowState;

const NEXT_HUB: &str = "next-hub-session";
const RUN_PAGE: &str = "https://github.com/example-org/shop/actions/runs/3";

struct Board {
    queue: DeployQueue,
    readings: DeployReadings,
    lines: DeployLines,
    next_reference: i64,
}

impl Board {
    fn of(queue: DeployQueue) -> Self {
        Self {
            queue,
            readings: DeployReadings::default(),
            lines: DeployLines::default(),
            next_reference: 1,
        }
    }

    /// With a hub that takes the lines, and a request that was typed into it.
    fn requested() -> Self {
        let mut board = Self::of(queue_with_hub(Hub::ReadsNotes));
        board.lines.declare(HUB, true);
        request(&mut board.queue, PULL, None, at(1));
        board.update(1);
        assert_eq!(board.send(2), [line("deploy requested", PULL)]);
        board
    }

    /// With no hub at all.
    fn without_hub() -> Self {
        let mut board = Self::of(DeployQueue::default());
        request(&mut board.queue, PULL, None, at(1));
        board.update(1);
        board
    }

    fn update(&mut self, second: i64) -> bool {
        self.lines.update(&self.queue, &self.readings, at(second))
    }

    fn follow(&mut self, github: &GitHub, seconds: RangeInclusive<i64>) {
        for second in seconds {
            follow(&mut self.readings, &self.queue, github, second..=second);
            self.update(second);
        }
    }

    fn ready(&mut self, is_ready: bool, second: i64) {
        self.lines.note_ready(PULL, is_ready, at(second));
        self.update(second);
    }

    fn deployments(&self) -> Deployments<'_> {
        Deployments {
            queue: &self.queue,
            readings: &self.readings,
            lines: &self.lines,
        }
    }

    fn due(&self) -> Vec<DueLine> {
        self.deployments().due(&RUNNING)
    }

    /// The messages that are due, without their marks.
    fn waiting(&self) -> Vec<String> {
        let sid = &self.queue.hub().unwrap().sid;
        self.due()
            .iter()
            .map(|due| unmarked(&due.message(sid, 0)))
            .collect()
    }

    /// Types everything that is due and returns the messages without their marks.
    fn send(&mut self, second: i64) -> Vec<String> {
        let sid = self.queue.hub().unwrap().sid.clone();
        let mut messages = Vec::new();
        for due in self.due() {
            let reference = due.reference.unwrap_or(self.next_reference);
            self.next_reference += 1;
            let applied = match due.kind {
                ShownKind::Press(_) => self.queue.record_sent(&due, reference, at(second)),
                ShownKind::Reading(_) => {
                    self.lines
                        .record_sent(&self.queue, &self.readings, &due, reference, at(second))
                }
            };
            assert!(applied.changed, "{due:?}");
            messages.push(unmarked(&due.message(&sid, reference)));
        }
        messages
    }

    fn answer(&self, hub: HubFacts<'_>, second: i64) -> DeploysAnswer {
        self.deployments()
            .answer(&facts(hub, &owners(), at(second)))
    }

    fn calls(&self, second: i64) -> Vec<Call> {
        let owners = owners();
        let facts = facts(ENDED, &owners, at(second));
        self.deployments().summary(&facts, &[]).unwrap().calls
    }

    fn call_keys(&self, second: i64) -> Vec<String> {
        self.calls(second)
            .into_iter()
            .map(|call| call.key)
            .collect()
    }

    fn accept_next_hub(&mut self, takes_lines: bool, second: i64) {
        assert!(self.queue.declare(NEXT_HUB, true, at(second)).changed);
        self.lines.declare(NEXT_HUB, takes_lines);
        assert!(self.queue.accept(NEXT_HUB, at(second)).unwrap().changed);
        self.update(second);
    }
}

fn unmarked(message: &str) -> String {
    message.rsplit_once(" [[").unwrap().0.to_owned()
}

fn line(what: &str, url: &str) -> String {
    format!("Board: {what}: {url} (deployment {ID})")
}

fn merged_with(status: &str, conclusion: Option<&str>) -> GitHub {
    let jobs = conclusion.map_or_else(Vec::new, |conclusion| {
        vec![job(
            1,
            "Ship",
            "completed",
            Some(conclusion),
            Some(3),
            Some(60),
        )]
    });
    GitHub {
        pulls: vec![(42, pull(MERGE, 1))],
        runs: vec![run(3, BUILD, "push", MERGE, status, conclusion)],
        jobs: vec![(3, jobs)],
        ..GitHub::default()
    }
}

fn gated() -> GitHub {
    GitHub {
        gates: vec!["production".to_owned()],
        ..merged_with("waiting", None)
    }
}

fn failed() -> GitHub {
    merged_with("completed", Some("failure"))
}

fn deployed() -> GitHub {
    merged_with("completed", Some("success"))
}

#[test]
fn each_line_is_typed_at_its_moment_and_once() {
    let mut board = Board::requested();
    assert_eq!(board.send(3), Vec::<String>::new());

    board.ready(true, 4);
    assert_eq!(board.send(4), [line("ready to merge", PULL)]);
    board.ready(true, 5);
    assert_eq!(board.send(5), Vec::<String>::new());

    board.follow(&gated(), 6..=100);
    assert_eq!(board.send(100), [line("gate waiting", RUN_PAGE)]);
    board.follow(&gated(), 101..=200);
    assert_eq!(board.send(200), Vec::<String>::new());

    board.follow(&failed(), 201..=300);
    assert_eq!(board.send(300), [line("run failed", RUN_PAGE)]);
    board.follow(&failed(), 301..=400);
    assert_eq!(board.send(400), Vec::<String>::new());

    let mut again = failed();
    again.runs[0].attempt = 2;
    board.follow(&again, 401..=600);
    assert_eq!(board.send(600), [line("run failed", RUN_PAGE)]);

    let mut ended = deployed();
    ended.runs[0].attempt = 3;
    board.follow(&ended, 601..=1200);
    assert_eq!(board.send(1200), [line("finished", PULL)]);
    board.follow(&ended, 1201..=1300);
    assert_eq!(board.send(1300), Vec::<String>::new());

    request_anew(&mut board, 1301);
    board.follow(&ended, 1302..=1900);
    assert_eq!(
        board.send(1900),
        [line("deploy requested", PULL), line("finished", PULL)]
    );
}

fn request_anew(board: &mut Board, second: i64) {
    let ended = board
        .queue
        .set_state(ID, RowState::Cancelled, None, at(second));
    assert!(ended.unwrap().changed);
    board.update(second);
    request(&mut board.queue, PULL, None, at(second));
    board.update(second);
}

#[test]
fn an_entry_is_told_of_in_the_order_things_became_due() {
    let mut board = Board::of(queue_with_hub(Hub::ReadsNotes));
    board.lines.declare(HUB, true);
    board.ready(true, 0);
    request(&mut board.queue, PULL, None, at(2));
    board.ready(true, 3);
    assert_eq!(
        board.waiting(),
        [line("deploy requested", PULL), line("ready to merge", PULL)]
    );
    let noted = board.queue.set_note(ID, Some("secret words"), at(5));
    assert!(noted.unwrap().changed);
    let waiting = board.waiting();
    assert_eq!(
        waiting,
        [
            format!("Board: deploy requested, with a note: {PULL} (deployment {ID})"),
            line("ready to merge, it has a note", PULL)
        ]
    );
}

#[test]
fn a_pull_request_is_told_of_again_when_it_is_ready_again() {
    let mut board = Board::requested();
    board.ready(true, 3);
    board.ready(false, 4);
    assert_eq!(board.send(4), Vec::<String>::new(), "never typed late");
    board.ready(true, 5);
    assert_eq!(board.send(5), [line("ready to merge", PULL)]);
    board.ready(false, 6);
    board.ready(true, 7);
    assert_eq!(board.send(7), [line("ready to merge", PULL)]);
}

#[test]
fn ready_is_open_undrafted_reviewed_if_asked_for_and_passing() {
    for (is_open, is_draft, review, passes, ready) in [
        (true, false, Some("APPROVED"), true, true),
        (true, false, Some(""), true, true),
        (true, false, None, true, true),
        (true, false, Some("REVIEW_REQUIRED"), true, false),
        (true, false, Some("CHANGES_REQUESTED"), true, false),
        (true, true, None, true, false),
        (false, false, None, true, false),
        (true, false, None, false, false),
    ] {
        assert_eq!(
            is_ready(is_open, is_draft, review, passes),
            ready,
            "{is_open} {is_draft} {review:?} {passes}"
        );
    }
}

#[test]
fn a_read_that_fails_changes_nothing() {
    let mut board = Board::requested();
    board.follow(&gated(), 5..=100);
    let waiting = board.waiting();
    assert_eq!(waiting, [line("gate waiting", RUN_PAGE)]);
    for second in 101..=400 {
        for read in board.readings.begin_round(&board.queue, at(second)).reads {
            let failed = Outcome::Failed(Failure::Timeout);
            board
                .readings
                .record(&read.request, failed, None, at(second));
        }
        board.readings.settle(&board.queue, at(second));
        board.update(second);
    }
    assert_eq!(board.waiting(), waiting);
}

#[test]
fn a_held_entry_is_not_told_to_go_on_until_the_owner_says_so() {
    let mut board = Board::requested();
    board.ready(true, 3);
    assert_eq!(board.send(4), [line("ready to merge", PULL)]);
    assert!(board.queue.hold(ID, "production", at(5)).unwrap().changed);
    board.follow(&gated(), 6..=100);
    assert_eq!(board.send(100), Vec::<String>::new());

    assert!(board.queue.go_on(ID, at(101)).unwrap().changed);
    board.update(101);
    assert_eq!(
        board.waiting(),
        [line("go on", PULL), line("gate waiting", RUN_PAGE)],
        "the pull request was merged meanwhile"
    );
}

#[test]
fn a_line_typed_before_the_hold_is_typed_again_after_go_on() {
    let mut board = Board::requested();
    board.ready(true, 3);
    board.send(4);
    assert!(board.queue.hold(ID, "production", at(5)).unwrap().changed);
    board.update(5);
    assert!(board.queue.go_on(ID, at(6)).unwrap().changed);
    board.update(6);
    assert_eq!(
        board.send(7),
        [line("go on", PULL), line("ready to merge", PULL)]
    );
    assert!(!board.update(8));
}

#[test]
fn a_failed_run_and_the_end_are_told_of_a_held_entry_too() {
    let mut board = Board::requested();
    assert!(board.queue.hold(ID, "production", at(3)).unwrap().changed);
    board.follow(&failed(), 4..=100);
    assert_eq!(board.waiting(), [line("run failed", RUN_PAGE)]);
}

#[test]
fn a_hub_that_does_not_take_the_lines_is_typed_none() {
    let mut board = Board::of(queue_with_hub(Hub::ReadsNotes));
    request(&mut board.queue, PULL, None, at(1));
    board.ready(true, 2);
    assert_eq!(board.waiting(), [line("deploy requested", PULL)]);
    let answer = board.answer(RUNNING, 3);
    assert!(!answer.hub.lines);
    assert_eq!(answer.entries[0].needs, None);
    assert_eq!(answer.entries[0].waits, None);
    assert_eq!(answer.entries[0].lines.len(), 1, "the request's alone");

    board.lines.declare(HUB, true);
    board.update(4);
    assert_eq!(
        board.waiting(),
        [line("deploy requested", PULL), line("ready to merge", PULL)]
    );
    assert!(board.answer(RUNNING, 4).hub.lines);

    board.lines.declare(HUB, false);
    board.update(5);
    for (second, github) in [(6, gated()), (201, failed()), (401, deployed())] {
        board.follow(&github, second..=second + 190);
        assert_eq!(board.waiting(), [line("deploy requested", PULL)]);
    }
}

#[test]
fn without_a_hub_the_owner_is_called_once_for_each_event() {
    let mut board = Board::without_hub();
    board.ready(true, 2);
    let keys = board.call_keys(3);
    let since = at(2).as_millisecond();
    let requested = at(1).as_millisecond();
    assert_eq!(
        keys,
        [format!("needs_hub:{ID}:{requested}:ready_to_merge:{since}")]
    );
    assert_eq!(json!(board.calls(3))[0]["needs"], "ready_to_merge");
    assert!(!board.update(4));
    assert_eq!(board.call_keys(60), keys);
    let answer = board.answer(ENDED, 4);
    assert_eq!(answer.hub.needing, 1);
    assert_eq!(json!(answer.entries[0])["needs"], json!("ready_to_merge"));

    board.follow(&gated(), 5..=100);
    let keys_at_gate = board.call_keys(100);
    assert_eq!(keys_at_gate.len(), 1);
    assert_ne!(keys_at_gate, keys);
    assert_eq!(json!(board.answer(ENDED, 100).entries[0])["needs"], "gate");
}

#[test]
fn a_new_hub_is_typed_what_stands_also_if_the_one_before_confirmed_it() {
    let mut board = Board::requested();
    board.ready(true, 3);
    board.send(4);
    let mark = crate::delivery_mark::mark(HUB, 2);
    assert!(board.lines.confirm_by_marks(&[mark]).changed);
    assert_eq!(
        board.answer(RUNNING, 5).entries[0].lines[1].state,
        LineState::Confirmed
    );

    board.accept_next_hub(true, 6);
    assert!(board.waiting().contains(&line("ready to merge", PULL)));
}

#[test]
fn a_hub_that_goes_on_under_a_new_session_is_not_typed_twice() {
    let mut board = Board::requested();
    board.ready(true, 3);
    board.send(4);
    assert!(board.lines.move_session(HUB, NEXT_HUB));
    assert!(board.queue.move_hub(HUB, NEXT_HUB).changed);
    board.update(5);
    assert_eq!(board.waiting(), Vec::<String>::new());
    assert!(board.answer(RUNNING, 5).hub.lines);
    let mark = crate::delivery_mark::mark(HUB, 2);
    assert!(board.lines.confirm_by_marks(&[mark]).changed);
}

#[test]
fn send_again_repeats_the_lines_of_both_kinds_under_their_numbers() {
    let mut board = Board::requested();
    board.ready(true, 3);
    board.send(4);
    let answer = board.answer(RUNNING, 1000);
    assert!(answer.entries[0].can.contains(&Action::Resend));

    let sent = send_again(
        &mut board.queue,
        &mut board.lines,
        &board.readings,
        ID,
        at(1000),
    )
    .unwrap();
    assert!(sent.queue.changed);
    assert!(sent.lines.changed);
    let due = board.due();
    let references: Vec<_> = due.iter().map(|due| due.reference).collect();
    assert_eq!(references, [Some(1), Some(2)]);
    board.send(1001);
    let refused = send_again(
        &mut board.queue,
        &mut board.lines,
        &board.readings,
        ID,
        at(1002),
    );
    assert!(refused.is_err());
}

#[test]
fn a_line_whose_sending_failed_stands_as_unconfirmed() {
    let mut board = Board::requested();
    board.ready(true, 3);
    let due = board.due().remove(0);
    board.send(4);
    assert!(board.lines.record_failed(&due, HUB, 2).changed);
    assert_eq!(
        board.answer(RUNNING, 4).entries[0].lines[1].state,
        LineState::Unconfirmed
    );
}

const NEXT_ID: &str = "deploy-example-org-shop-43";
const NEXT_PULL: &str = "https://github.com/example-org/shop/pull/43";

/// A second pull request of a repository whose last deployment taught which runs to expect, so
/// that the next run is looked for. Returns the board and what GitHub tells of it.
fn second_deployment() -> (Board, GitHub) {
    let mut board = Board::requested();
    let mut github = deployed();
    github.runs.push(run(
        65,
        DEPLOY,
        "workflow_run",
        MERGE,
        "completed",
        Some("success"),
    ));
    github.jobs.push((65, github.jobs[0].1.clone()));
    board.follow(&github, 3..=60);
    hub_run(&mut board.queue, ID, 65);
    board.follow(&github, 61..=300);
    let ended = board
        .queue
        .set_state(ID, RowState::Succeeded, None, at(301));
    assert!(ended.unwrap().changed);
    request(&mut board.queue, NEXT_PULL, None, at(302));
    board.update(302);
    board.send(303);
    github.pulls.push((43, pull(LATER, 310)));
    github
        .runs
        .push(run(312, BUILD, "push", LATER, "completed", Some("success")));
    github.jobs.push((312, github.jobs[0].1.clone()));
    (board, github)
}

fn finished_next() -> String {
    format!("Board: finished: {NEXT_PULL} (deployment {NEXT_ID})")
}

#[test]
fn done_that_is_not_settled_is_never_typed() {
    let (mut board, github) = second_deployment();
    board.follow(&github, 304..=2000);
    assert_eq!(board.waiting(), [finished_next()]);

    for (refuses, has_more) in [(true, false), (false, true)] {
        let (mut board, mut github) = second_deployment();
        github.refuses_next_runs = refuses;
        github.has_more_next_runs = has_more;
        board.follow(&github, 304..=2000);
        assert_eq!(board.waiting(), Vec::<String>::new());
    }
}

#[test]
fn done_taken_back_by_a_run_found_before_it_settled_is_never_typed() {
    let standing = |board: &Board, second: i64| {
        let answer = json!(board.answer(RUNNING, second));
        let entries = answer["entries"].as_array().unwrap().iter();
        let mut next = entries.filter(|entry| entry["id"] == NEXT_ID);
        next.next().unwrap()["standing"]["kind"].clone()
    };
    let (mut board, mut github) = second_deployment();
    github.has_more_next_runs = true;
    board.follow(&github, 304..=2000);
    assert_eq!(standing(&board, 2000), "done");
    assert_eq!(board.waiting(), Vec::<String>::new());

    github.has_more_next_runs = false;
    github
        .runs
        .push(run(313, DEPLOY, "workflow_run", LATER, "in_progress", None));
    github.jobs.push((313, Vec::new()));
    board.follow(&github, 2001..=4000);
    assert_ne!(standing(&board, 4000), "done");
    assert_eq!(board.waiting(), Vec::<String>::new());
}

#[test]
fn a_restart_before_the_end_was_typed_looks_again_and_types_it_once() {
    let (mut board, github) = second_deployment();
    board.follow(&github, 304..=2000);
    let restart = |board: &mut Board| {
        let content = board.readings.encode().unwrap();
        board.readings = DeployReadings::decode(&content).unwrap();
    };
    restart(&mut board);
    board.follow(&github, 2001..=4000);
    assert_eq!(board.send(4000), [finished_next()]);

    restart(&mut board);
    board.follow(&github, 4001..=6000);
    assert_eq!(board.waiting(), Vec::<String>::new());
}

#[test]
fn an_ambiguous_entry_is_not_told_as_finished() {
    let mut board = Board::requested();
    board.follow(&deployed(), 3..=900);
    assert_eq!(board.waiting(), [line("finished", PULL)]);

    let content = board.readings.encode().unwrap();
    let mut content: Value = serde_json::from_slice(&content).unwrap();
    content["readings"]["entries"][ID]["isAmbiguous"] = true.into();
    board.readings = DeployReadings::decode(content.to_string().as_bytes()).unwrap();
    assert_eq!(board.waiting(), Vec::<String>::new());
    board.update(901);
    assert_eq!(board.waiting(), Vec::<String>::new());
}

#[test]
fn only_unfinished_pull_requests_that_are_not_merged_are_read() {
    let mut board = Board::without_hub();
    request(&mut board.queue, OTHER_PULL, None, at(2));
    assert_eq!(
        pulls_to_read(&board.queue, &board.readings),
        [PULL, OTHER_PULL]
    );
    board.follow(&deployed(), 3..=10);
    assert_eq!(pulls_to_read(&board.queue, &board.readings), [OTHER_PULL]);
}

#[test]
fn the_lines_are_read_as_they_were_written() {
    let mut board = Board::requested();
    board.ready(true, 3);
    board.send(4);
    board.follow(&gated(), 5..=100);
    for lines in [DeployLines::default(), board.lines.clone()] {
        let content = lines.encode().unwrap();
        assert_eq!(DeployLines::decode(&content).unwrap(), lines);
    }
    board.lines = DeployLines::decode(&board.lines.encode().unwrap()).unwrap();
    assert_eq!(board.waiting(), [line("gate waiting", RUN_PAGE)]);
    let mark = crate::delivery_mark::mark(HUB, 2);
    assert!(board.lines.confirm_by_marks(&[mark]).changed);

    for stored in [
        board.queue.encode().unwrap(),
        board.readings.encode().unwrap(),
    ] {
        let stored = String::from_utf8(stored).unwrap();
        for word in ["ready_to_merge", "gate_waiting", "takesLines"] {
            assert!(!stored.contains(word), "{word}");
        }
    }
}

#[test]
fn a_file_of_the_lines_that_is_not_understood_is_refused() {
    let mut board = Board::requested();
    board.ready(true, 3);
    board.follow(&gated(), 5..=100);
    let stored: Value = serde_json::from_slice(&board.lines.encode().unwrap()).unwrap();
    let read = |content: &Value| DeployLines::decode(content.to_string().as_bytes());

    assert!(matches!(
        DeployLines::decode(b"{"),
        Err(FileError::Unreadable { .. })
    ));
    let mut more = stored.clone();
    more["lines"]["more"] = 1.into();
    assert!(matches!(read(&more), Err(FileError::Unreadable { .. })));
    assert!(matches!(
        read(&json!({"version": 2, "rows": []})),
        Err(FileError::OtherVersion(2))
    ));
    let mut address = stored;
    for record in address["lines"]["records"].as_array_mut().unwrap() {
        if let Some(run) = record.pointer_mut("/line/kind/gate_waiting/run") {
            *run = "any text".into();
        }
    }
    assert!(matches!(read(&address), Err(FileError::Unsound)));
}

#[test]
fn an_entry_that_waits_for_nothing_has_no_needs() {
    let mut board = Board::requested();
    board.ready(true, 3);
    let answer = board.answer(RUNNING, 4);
    assert_eq!(answer.entries[0].waits, None);
    assert_eq!(answer.entries[0].needs, None);
    assert_eq!(answer.hub.needing, 0);
    let ended = board.answer(ENDED, 4);
    assert_eq!(ended.entries[0].waits, Some(Waits::NeedsHub));
}

#[test]
fn a_hub_that_is_accepted_later_is_typed_what_stands() {
    let mut board = Board::without_hub();
    board.ready(true, 2);
    accept(&mut board.queue, HUB, Hub::ReadsNotes, at(3));
    board.lines.declare(HUB, true);
    board.update(3);
    assert!(board.waiting().contains(&line("ready to merge", PULL)));
}
