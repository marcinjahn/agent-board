//! The desktop notification about input that a running session has not taken.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

use common::{Board, wait_until};
use serde_json::json;
use tempfile::TempDir;

/// The time of a hand-back is stored to the second, so it may count as up to a second older than
/// it is: the threshold leaves a watcher two seconds at the least to take a hand-back first.
const REMIND_AFTER_SECONDS: u64 = 3;
/// Long enough for the server to have looked at the boards several times past the threshold.
const SETTLE: Duration = Duration::from_secs(REMIND_AFTER_SECONDS + 3);

/// A board whose desktop has a `notify-send` that writes down each notification.
struct Reminders {
    board: Board,
    notifications: PathBuf,
    _stubs: TempDir,
}

impl Reminders {
    fn new() -> Self {
        Self::remind_after(REMIND_AFTER_SECONDS)
    }

    fn remind_after(seconds: u64) -> Self {
        let stubs = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a stub directory");
        let notifications = stubs.path().join("notifications");
        let script = stubs.path().join("notify-send");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf \"%s|\" \"$@\" >>\"{path}\"\necho >>\"{path}\"\n",
                path = notifications.display()
            ),
        )
        .expect("a notify-send stand-in");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("an executable");
        common::write_failing_gh(stubs.path());
        let inherited = std::env::var("PATH").expect("a PATH");
        let path = format!("{}:{inherited}", stubs.path().display());
        let board = Board::serving_with(&[
            ("SESSION_BOARD_REMIND_AFTER_SECONDS", &seconds.to_string()),
            ("PATH", &path),
        ]);
        board.session("s1", &json!({"title": "updating icons"}));
        board.item(
            "s1",
            "pick-ttl",
            &json!({"kind": "decision", "title": "Pick a TTL"}),
        );
        Self {
            board,
            notifications,
            _stubs: stubs,
        }
    }

    fn notified(&self) -> Vec<String> {
        fs::read_to_string(&self.notifications)
            .map_or_default(|text| text.lines().map(str::to_owned).collect())
    }
}

mod input_a_live_session_does_not_take {
    use super::*;

    #[test]
    fn is_announced_on_the_desktop_once() {
        let reminders = Reminders::new();
        let board = &reminders.board;
        board.make_live("s1");

        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        assert!(wait_until(SETTLE, || !reminders.notified().is_empty()));
        sleep(SETTLE);

        let notified = reminders.notified();
        let [notification] = notified.as_slice() else {
            panic!("one notification: {notified:?}");
        };
        assert!(
            notification.contains("updating icons: Claude has not seen your input"),
            "{notification}"
        );
        assert!(notification.contains("Pick a TTL"), "{notification}");
        assert_eq!(board.events(Some("reminded")).len(), 1);
    }

    #[test]
    fn is_not_announced_once_a_watcher_woke_the_session_with_it() {
        let reminders = Reminders::new();
        let board = &reminders.board;
        board.make_live("s1");
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));

        board.woken_with("s1", "w1");
        sleep(SETTLE);

        assert_eq!(reminders.notified(), Vec::<String>::new());
    }

    #[test]
    fn is_announced_when_the_watcher_that_took_it_vanished_and_no_other_came() {
        let reminders = Reminders::new();
        let board = &reminders.board;
        board.make_live("s1");
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));

        board.claim(
            "s1",
            Some(&json!({"watcher": "killed-with-the-reply", "start": true})),
        );

        assert!(wait_until(SETTLE, || !reminders.notified().is_empty()));
    }

    #[test]
    fn is_not_announced_once_the_session_read_it_with_show() {
        let reminders = Reminders::new();
        let board = &reminders.board;
        board.make_live("s1");
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));

        board.show("s1");
        sleep(SETTLE);

        assert_eq!(reminders.notified(), Vec::<String>::new());
    }

    #[test]
    fn is_not_announced_for_a_session_that_has_ended() {
        let reminders = Reminders::new();
        let board = &reminders.board;
        board.make_ended("s1");

        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        sleep(SETTLE);

        assert_eq!(reminders.notified(), Vec::<String>::new());
    }

    #[test]
    fn is_announced_although_another_board_cannot_be_checked() {
        let reminders = Reminders::new();
        let board = &reminders.board;
        board.session("odd", &json!({"title": "test session"}));
        board.item(
            "odd",
            "merge-pr-1",
            &json!({"kind": "action", "title": "Merge #1"}),
        );
        board.hand_back("odd", "merge-pr-1", &json!({"done": true}));
        let mut odd: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(board.board_file("odd")).expect("a board"))
                .expect("a JSON board");
        odd["items"]["merge-pr-1"]["user"]["at"] = json!("not a time");
        fs::write(board.board_file("odd"), odd.to_string()).expect("a board file");
        board.make_live("odd");
        board.make_live("s1");

        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        assert!(wait_until(SETTLE, || !reminders.notified().is_empty()));
        sleep(SETTLE);

        assert_eq!(reminders.notified().len(), 1);
        assert_eq!(
            board
                .server_log()
                .matches("cannot check the board of session odd")
                .count(),
            1
        );
    }
}

mod with_reminders_turned_off {
    use super::*;

    #[test]
    fn input_a_live_session_does_not_take_is_not_announced() {
        let reminders = Reminders::remind_after(0);
        let board = &reminders.board;
        board.make_live("s1");

        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        sleep(SETTLE);

        assert_eq!(reminders.notified(), Vec::<String>::new());
    }
}
