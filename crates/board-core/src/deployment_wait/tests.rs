use serde_json::json;

use super::*;
use crate::board::Link;
use crate::delivery_mark::mark;
use crate::deploy_follow::test_support::{
    BUILD, GitHub, ID, MERGE, OTHER_PULL, PULL, add, answer, at, follow, job, pull, queue_of, run,
    set,
};
use crate::deploy_follow::{DeployReadings, Following, PullState};
use crate::deploy_queue::DeployQueue;
use crate::deployments::RowState;

const DAYS_14: i64 = 14 * 24 * 3600;

/// The board of a session that takes deliveries.
fn board() -> Board {
    let mut board = Board::from_value(json!({
        "version": 1, "seq": 9, "session": {"title": "S"}, "items": {}, "deliveries": {},
    }))
    .unwrap();
    board.set_link(&Link {
        name: "work".to_owned(),
        program_pid: 1,
        location: "host".to_owned(),
        cwd: "/".to_owned(),
        takes_deliveries: true,
    });
    board
}

fn waiting(url: &str, point: WaitFor) -> Board {
    let mut board = board();
    assert!(add_wait(&mut board, url, point, at(0)).unwrap());
    board
}

fn lines(board: &Board) -> Vec<String> {
    due_answers(board)
        .into_iter()
        .map(|due| {
            let message = due.message("s1", 1);
            message
                .trim_end_matches(&mark("s1", 1))
                .trim_end()
                .to_owned()
        })
        .collect()
}

fn line(what: &str) -> Vec<String> {
    vec![format!("Board: {what}")]
}

fn read_as(board: &mut Board, state: PullState, second: i64) {
    note_pull(board, PULL, state, Some("A title"), at(second));
}

fn judge(board: &mut Board, queue: &DeployQueue, readings: &DeployReadings, second: i64) {
    judge_waits(board, queue, readings, true, at(second));
}

/// A merge whose build and deployment ended so.
fn github(conclusion: &str) -> GitHub {
    GitHub {
        pulls: vec![(42, pull(MERGE, 1))],
        runs: vec![run(3, BUILD, "push", MERGE, "completed", Some(conclusion))],
        jobs: vec![(
            3,
            vec![job(
                1,
                "Ship",
                "completed",
                Some(conclusion),
                Some(4),
                Some(90),
            )],
        )],
        ..GitHub::default()
    }
}

fn waited() -> Vec<PullRequest> {
    vec![PullRequest::from_url(PULL).unwrap()]
}

/// Follows `PULL` outside the queue, which `queue` is.
fn follow_outside(readings: &mut DeployReadings, github: &GitHub, seconds: (i64, i64)) {
    let queue = DeployQueue::default();
    let waited = waited();
    let following = Following {
        queue: &queue,
        waited: &waited,
    };
    follow(readings, following, github, seconds.0..=seconds.1);
}

#[test]
fn a_merge_answers_the_wait_for_it_and_begins_the_following_of_the_other() {
    let mut board = waiting(PULL, WaitFor::Merged);
    assert!(add_wait(&mut board, PULL, WaitFor::Deployed, at(1)).unwrap());
    read_as(&mut board, PullState::Open, 2);
    assert_eq!(lines(&board), [""; 0]);
    assert_eq!(waited_until_deployed(&board), []);

    read_as(&mut board, PullState::Merged, 3);
    assert_eq!(lines(&board), line(&format!("merged: {PULL}")));
    assert_eq!(waited_until_deployed(&board), waited());
    assert_eq!(open_wait_urls(&board), [PULL]);
}

#[test]
fn a_pull_request_closed_without_a_merge_answers_both_points() {
    for (point, what) in [
        (WaitFor::Merged, "will not be merged"),
        (WaitFor::Deployed, "will not be deployed"),
    ] {
        let mut board = waiting(PULL, point);
        read_as(&mut board, PullState::Closed, 2);
        assert_eq!(lines(&board), line(&format!("{what}: {PULL} (closed)")));
    }
}

#[test]
fn a_finished_entry_answers_even_with_following_off() {
    for (state, expected) in [
        (RowState::Succeeded, format!("deployed: {PULL}")),
        (
            RowState::Cancelled,
            format!("will not be deployed: {PULL} (cancelled)"),
        ),
    ] {
        let mut board = waiting(PULL, WaitFor::Deployed);
        let mut queue = queue_of(PULL);
        set(&mut queue, ID, state, 1);
        judge_waits(&mut board, &queue, &DeployReadings::default(), false, at(2));
        assert_eq!(lines(&board), line(&expected));
    }
}

#[test]
fn a_queued_entry_that_failed_answers_nothing_until_it_is_finished() {
    let mut board = waiting(PULL, WaitFor::Deployed);
    read_as(&mut board, PullState::Merged, 1);
    let mut queue = queue_of(PULL);
    let mut readings = DeployReadings::default();
    follow(&mut readings, &queue, &github("failure"), 5..=100);
    set(&mut queue, ID, RowState::Failed, 101);
    judge(&mut board, &queue, &readings, 1000);
    judge(&mut board, &queue, &readings, 2000);
    assert_eq!(lines(&board), [""; 0]);
}

#[test]
fn a_queued_entry_is_answered_only_once_its_done_is_settled() {
    let mut board = waiting(PULL, WaitFor::Deployed);
    let queue = queue_of(PULL);
    let mut readings = DeployReadings::default();
    for second in 5..=300 {
        follow(&mut readings, &queue, &github("success"), second..=second);
        judge(&mut board, &queue, &readings, second);
        let is_settled = readings.is_settled(&queue.entries()[0]);
        assert_eq!(!lines(&board).is_empty(), is_settled, "at {second}");
    }
    assert_eq!(lines(&board), line(&format!("deployed: {PULL}")));
}

#[test]
fn a_pull_request_outside_the_queue_is_followed_until_it_is_deployed() {
    let mut board = waiting(PULL, WaitFor::Deployed);
    read_as(&mut board, PullState::Merged, 1);
    let queue = DeployQueue::default();
    let mut readings = DeployReadings::default();
    follow_outside(&mut readings, &github("success"), (5, 40));

    let shown =
        answer(&queue, 40).with_waiting(&waiters(&board, "s1", Some("S")), &readings, at(40));
    assert_eq!(shown.entries.len(), 0, "it is no entry");
    assert_eq!(shown.followed.len(), 1);
    assert_eq!(shown.followed[0].title.as_deref(), Some("A title"));
    assert_eq!(shown.followed[0].waiting[0].sid, "s1");

    follow_outside(&mut readings, &github("success"), (41, 300));
    judge(&mut board, &queue, &readings, 300);
    assert_eq!(lines(&board), line(&format!("deployed: {PULL}")));
}

#[test]
fn a_failure_outside_the_queue_answers_after_five_minutes() {
    let mut board = waiting(PULL, WaitFor::Deployed);
    read_as(&mut board, PullState::Merged, 1);
    let queue = DeployQueue::default();
    let mut readings = DeployReadings::default();
    follow_outside(&mut readings, &github("failure"), (5, 100));

    judge(&mut board, &queue, &readings, 100);
    judge(&mut board, &queue, &readings, 399);
    assert_eq!(lines(&board), [""; 0]);
    judge(&mut board, &queue, &readings, 400);
    assert_eq!(
        lines(&board),
        line(&format!("will not be deployed: {PULL} (failed)"))
    );
}

#[test]
fn a_pull_request_queued_later_is_taken_over_by_its_entry() {
    let mut board = waiting(PULL, WaitFor::Deployed);
    read_as(&mut board, PullState::Merged, 1);
    let mut queue = DeployQueue::default();
    let mut readings = DeployReadings::default();
    follow_outside(&mut readings, &github("success"), (5, 40));
    add(&mut queue, PULL, 41);
    let waited = waited();
    let following = Following {
        queue: &queue,
        waited: &waited,
    };
    follow(&mut readings, following, &github("success"), 41..=60);

    let shown = answer(&queue, 60).with_waiting(&waiters(&board, "s1", None), &readings, at(60));
    assert_eq!(shown.followed.len(), 0);
    assert_eq!(shown.entries[0].waiting.len(), 1);
}

#[test]
fn the_reads_of_the_queue_go_before_those_of_a_wait() {
    let queue = queue_of(OTHER_PULL);
    let waited = waited();
    let following = Following {
        queue: &queue,
        waited: &waited,
    };
    let round = DeployReadings::default().begin_round(following, at(5));
    let repositories: Vec<_> = round
        .reads
        .iter()
        .map(|read| read.request.repository.name.as_str())
        .collect();
    assert_eq!(repositories, ["depot", "shop"]);
}

#[test]
fn at_a_used_up_limit_of_starts_the_queue_is_still_read() {
    let queue = queue_of(OTHER_PULL);
    let waited: Vec<_> = (1..=30)
        .map(|number| format!("https://github.com/example-org/shop/pull/{number}"))
        .filter_map(|url| PullRequest::from_url(&url))
        .collect();
    let following = Following {
        queue: &queue,
        waited: &waited,
    };
    let mut readings = DeployReadings::default();

    let first = readings.begin_round(following, at(5));

    assert_eq!(first.reads.len(), 20);
    assert_eq!(first.reads[0].request.repository.name, "depot");
    assert_eq!(readings.begin_round(following, at(6)).reads, []);
}

#[test]
fn a_done_outside_the_queue_that_is_not_settled_answers_nothing() {
    let mut board = waiting(PULL, WaitFor::Deployed);
    read_as(&mut board, PullState::Merged, 1);
    let queue = DeployQueue::default();
    let mut readings = DeployReadings::default();
    follow_outside(&mut readings, &github("success"), (5, 300));

    let mut kept = serde_json::to_value(&readings).unwrap();
    for reading in kept["entries"].as_object_mut().unwrap().values_mut() {
        reading["isAmbiguous"] = json!(true);
    }
    let unsettled: DeployReadings = serde_json::from_value(kept).unwrap();
    let shown = answer(&queue, 300).with_waiting(&waiters(&board, "s1", None), &unsettled, at(300));
    let shown = serde_json::to_value(&shown.followed[0]).unwrap();
    assert_eq!(shown["standing"]["kind"], "done");
    judge(&mut board, &queue, &unsettled, 300);

    assert_eq!(lines(&board), [""; 0]);
}

#[test]
fn with_following_off_only_the_age_ends_a_wait_outside_the_queue() {
    let mut board = waiting(PULL, WaitFor::Deployed);
    read_as(&mut board, PullState::Merged, 1);
    let queue = DeployQueue::default();
    let mut readings = DeployReadings::default();
    follow_outside(&mut readings, &github("success"), (5, 300));

    judge_waits(&mut board, &queue, &readings, false, at(DAYS_14 - 1));
    assert_eq!(lines(&board), [""; 0]);
    judge_waits(&mut board, &queue, &readings, false, at(DAYS_14));
    assert_eq!(
        lines(&board),
        line(&format!("no longer waiting after 14 days: {PULL}"))
    );
}

#[test]
fn the_same_wait_again_keeps_its_time_and_the_other_point_is_a_second_one() {
    let mut board = waiting(PULL, WaitFor::Merged);
    let shouted = "https://github.com/Example-Org/Shop/pull/42";
    assert!(!add_wait(&mut board, shouted, WaitFor::Merged, at(50)).unwrap());
    assert_eq!(waiters(&board, "s1", None)[0].view.since, at(0));
    assert!(add_wait(&mut board, PULL, WaitFor::Deployed, at(50)).unwrap());
    assert_eq!(waiters(&board, "s1", None).len(), 2);
    assert_eq!(open_wait_urls(&board), [PULL]);

    assert!(take_back_waits(&mut board, PULL).unwrap());
    assert!(!take_back_waits(&mut board, PULL).unwrap());
    assert_eq!(open_wait_urls(&board), [""; 0]);
}

#[test]
fn one_open_wait_too_many_and_an_address_of_no_pull_request_are_refused() {
    let mut board = board();
    let url = |number| format!("https://github.com/example-org/shop/pull/{number}");
    for number in 1..=MAX_OPEN_WAITS {
        assert!(add_wait(&mut board, &url(number), WaitFor::Merged, at(0)).unwrap());
    }
    assert_eq!(
        add_wait(&mut board, &url(99), WaitFor::Merged, at(1)),
        Err(WaitRefusal::TooMany)
    );
    assert!(!add_wait(&mut board, &url(1), WaitFor::Merged, at(1)).unwrap());
    for address in ["https://github.com/example-org/shop", "soon"] {
        assert_eq!(
            add_wait(&mut board, address, WaitFor::Merged, at(1)),
            Err(WaitRefusal::NotAPullRequest)
        );
    }
}

#[test]
fn an_answer_typed_before_a_restart_is_not_typed_again_and_is_dropped_by_its_mark() {
    let mut board = waiting(PULL, WaitFor::Merged);
    read_as(&mut board, PullState::Merged, 1);
    let due = due_answers(&board).remove(0);
    let restarted = Board::from_value(serde_json::to_value(&board).unwrap()).unwrap();
    assert_eq!(due_answers(&restarted), std::slice::from_ref(&due));
    assert_eq!(
        due.message("s1", 10),
        format!("Board: merged: {PULL} {}", mark("s1", 10))
    );

    assert!(record_answer_sent(&mut board, "s1", &due, 10, at(2)).changed);
    assert!(!record_answer_sent(&mut board, "s1", &due, 11, at(2)).changed);
    let mut board = Board::from_value(serde_json::to_value(&board).unwrap()).unwrap();
    assert_eq!(due_answers(&board), []);
    assert!(!board.is_bare());

    assert!(confirm_answers_by_marks(&mut board, &[mark("s1", 10)]).changed);
    assert!(board.get(MEMBER).is_none());
}

#[test]
fn a_failed_send_is_recorded_and_the_answer_is_not_typed_again() {
    let mut board = waiting(PULL, WaitFor::Merged);
    read_as(&mut board, PullState::Merged, 1);
    let due = due_answers(&board).remove(0);
    assert!(record_answer_sent(&mut board, "s1", &due, 10, at(2)).changed);
    assert!(record_answer_failed(&mut board, "s1", &due, 10).changed);
    assert_eq!(due_answers(&board), []);
}
