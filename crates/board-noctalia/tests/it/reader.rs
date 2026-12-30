#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use serde_json::json;

use crate::shell::{Entry, Shell, answer, trouble};

#[test]
fn the_command_is_run_as_a_list_of_arguments_on_the_interval_that_is_set() {
    let shell = Shell::new();
    let reader = shell.start("reader.luau");
    assert_eq!(shell.interval(), Some(5000.0));
    assert_eq!(shell.runs(), [["agent-board", "waiting", "--json"]]);

    shell.prints(&answer(0, &[]));
    shell.set("interval", json!(20));
    reader.call("onConfigChanged");
    assert_eq!(shell.interval(), Some(20_000.0));
    assert_eq!(shell.runs().len(), 2);
}

#[test]
fn no_second_run_starts_while_one_is_going() {
    let shell = Shell::new();
    let reader = shell.start("reader.luau");
    reader.call("update");
    assert_eq!(shell.runs().len(), 1);

    shell.prints(&answer(0, &[]));
    reader.call("update");
    assert_eq!(shell.runs().len(), 2);
}

/// Lets update after update pass until another run starts, and tells how many it took.
fn updates_until_the_next_run(shell: &Shell, reader: &Entry) -> usize {
    let runs = shell.runs().len();
    (1..=20)
        .find(|_| {
            reader.call("update");
            shell.runs().len() > runs
        })
        .expect("a run that never ends is given up")
}

#[test]
fn a_run_that_never_ends_is_given_up_as_a_failed_reading() {
    // The first update may come at any moment after the start, so whole intervals count from there.
    for (interval, updates) in [(2, 6), (5, 3), (60, 2)] {
        let shell = Shell::new();
        shell.set("interval", json!(interval));
        let reader = shell.start("reader.luau");
        let _mark = shell.start("mark.luau");

        assert_eq!(updates_until_the_next_run(&shell, &reader), updates);
        assert_eq!(shell.tooltip(), "Reading agent-board");
        assert_eq!(updates_until_the_next_run(&shell, &reader), updates);
        assert_eq!(shell.tooltip(), "agent-board cannot be reached");
    }
}

#[test]
fn a_changed_interval_gives_a_run_that_is_going_its_whole_time() {
    let shell = Shell::new();
    let reader = shell.start("reader.luau");
    reader.call("update");
    shell.set("interval", json!(60));
    reader.call("onConfigChanged");

    reader.call("update");
    assert_eq!(shell.runs().len(), 1);
    reader.call("update");
    assert_eq!(shell.runs().len(), 2);
}

#[test]
fn the_reading_recovers_after_a_run_that_was_given_up() {
    let shell = Shell::new();
    let reader = shell.start("reader.luau");
    let _mark = shell.start("mark.luau");
    updates_until_the_next_run(&shell, &reader);
    updates_until_the_next_run(&shell, &reader);
    assert_eq!(shell.tooltip(), "agent-board cannot be reached");

    shell.latest_prints(&answer(3, &[]));
    assert_eq!(shell.tooltip(), "3 waiting for you");
    reader.call("update");
    assert_eq!(shell.runs().len(), 4);
}

#[test]
fn a_late_answer_of_a_run_that_was_given_up_changes_nothing() {
    let shell = Shell::new();
    let reader = shell.start("reader.luau");
    let _mark = shell.start("mark.luau");
    updates_until_the_next_run(&shell, &reader);

    shell.prints(&answer(7, &[]));
    assert_eq!(shell.tooltip(), "Reading agent-board");
    reader.call("update");
    assert_eq!(shell.runs().len(), 2, "the newer run is still going");

    shell.prints(&answer(3, &[]));
    assert_eq!(shell.tooltip(), "3 waiting for you");
}

#[test]
fn the_program_is_the_one_set_then_the_one_that_installed_the_widget() {
    let shell = Shell::new();
    shell.has_programs(&["/opt/board/agent-board", "/home/someone/bin/agent-board"]);
    shell.install("/opt/board/agent-board", "1.0.0");
    let reader = shell.start("reader.luau");
    assert_eq!(shell.last_run()[0], "/opt/board/agent-board");
    shell.prints(&answer(0, &[]));

    shell.set("command", json!("~/bin/agent-board"));
    reader.call("update");
    assert_eq!(
        shell.last_run(),
        ["/home/someone/bin/agent-board", "waiting", "--json"]
    );
}

#[test]
fn a_document_counts_whatever_the_exit_code() {
    let shell = Shell::new();
    let _reader = shell.start("reader.luau");
    let _mark = shell.start("mark.luau");

    shell.ends_with(4, &trouble("older board").to_string(), false);

    assert_eq!(
        shell.tooltip(),
        "The board is older than this widget: restart it"
    );
}

#[test]
fn a_run_without_a_usable_document_is_a_failed_reading() {
    let whole = answer(3, &[]).to_string();
    let without_a_total = json!({ "state": "ok", "version": 2 }).to_string();
    let endings = [
        (whole.as_str(), true),
        ("", false),
        ("agent-board: something went wrong", false),
        ("[]", false),
        ("{\"state\":\"dancing\"}", false),
        (without_a_total.as_str(), false),
    ];
    for (stdout, timed_out) in endings {
        let shell = Shell::new();
        let reader = shell.start("reader.luau");
        let _mark = shell.start("mark.luau");
        shell.ends_with(1, stdout, timed_out);
        assert_eq!(shell.tooltip(), "Reading agent-board", "after {stdout:?}");

        reader.call("update");
        shell.ends_with(1, stdout, timed_out);
        assert_eq!(
            shell.tooltip(),
            "agent-board cannot be reached",
            "after {stdout:?}"
        );
    }
}

#[test]
fn a_program_that_does_not_start_is_a_failed_reading_and_is_tried_again() {
    let shell = Shell::new();
    shell.refuses_to_start_programs();
    let reader = shell.start("reader.luau");
    let _mark = shell.start("mark.luau");
    reader.call("update");

    assert_eq!(shell.runs().len(), 2);
    assert_eq!(shell.tooltip(), "agent-board cannot be reached");
}

#[test]
fn a_program_that_is_not_there_is_not_run() {
    let shell = Shell::new();
    shell.has_programs(&[]);
    let _reader = shell.start("reader.luau");

    assert_eq!(shell.runs(), Vec::<Vec<String>>::new());
}
