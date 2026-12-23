#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use board_core::time::format_seconds;
use common::{Harness, capture_logs, logged};
use jiff::{Span, Timestamp};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::task::JoinHandle;

const REMIND_AFTER: Duration = Duration::from_secs(1);

/// Long enough for every check that is due to have run, which is every quarter of a second.
const SEVERAL_CHECKS: Duration = Duration::from_millis(900);

const LONG_AGO: &str = "2020-01-01T00:00:00Z";

/// A server whose `notify-send` is a script that records what it is given.
struct Desk {
    board: Harness,
    log: PathBuf,
    _script: TempDir,
}

impl Desk {
    fn new() -> Self {
        Self::reminding_after(Some(REMIND_AFTER))
    }

    fn reminding_after(remind_after: Option<Duration>) -> Self {
        let script = tempfile::tempdir().expect("temporary directory");
        let log = script.path().join("calls");
        let program = script.path().join("notify-send");
        fs::write(
            &program,
            format!(
                "#!/bin/sh\n{{ printf '%s\\n' \"$@\"; echo ---; }} >> {}\n",
                log.display()
            ),
        )
        .expect("script");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("executable");
        let board =
            Harness::with_notify_program(|config| config.remind_after = remind_after, program);
        Self {
            board,
            log,
            _script: script,
        }
    }

    /// Starts what the server does in the background.
    fn start(&self) -> Option<JoinHandle<()>> {
        self.board.app.spawn_background()
    }

    /// What each call of `notify-send` was given, oldest first.
    fn calls(&self) -> Vec<Vec<String>> {
        let Ok(text) = fs::read_to_string(&self.log) else {
            return Vec::new();
        };
        text.split("---\n")
            .filter(|call| !call.is_empty())
            .map(|call| call.lines().map(str::to_owned).collect())
            .collect()
    }

    /// The sessions announced, by the title that the summaries start with.
    fn announced(&self) -> Vec<String> {
        self.calls()
            .iter()
            .map(|call| call[1].split(':').next().unwrap_or_default().to_owned())
            .collect()
    }

    async fn until_announced(&self, calls: usize) {
        for _ in 0..400 {
            if self.calls().len() >= calls {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{calls} reminders were not shown: {:?}", self.calls());
    }

    /// Marks the session as running for as long as the file is kept.
    fn live(&self, sid: &str) -> File {
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    fn reminded(&self) -> Vec<Value> {
        self.board
            .events()
            .into_iter()
            .filter(|event| event["event"] == "reminded")
            .collect()
    }
}

fn hand_back(title: &str, at: &str) -> Value {
    json!({
        "kind": "decision",
        "status": "open",
        "title": title,
        "user": {"answer": "A", "at": at, "seq": 3},
    })
}

fn board(title: &str, items: &Value, deliveries: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 10,
        "session": {"title": title},
        "items": items,
        "deliveries": deliveries,
    })
}

fn waiting(title: &str) -> Value {
    board(
        title,
        &json!({"pick": hand_back("Pick one", LONG_AGO)}),
        &json!({}),
    )
}

fn delivery(fields: &Value) -> Value {
    let mut delivery = json!({"ref": 3, "count": 0, "watcher": null, "confirmed": false});
    delivery
        .as_object_mut()
        .expect("an object")
        .extend(fields.as_object().expect("an object").clone());
    json!({"pick": delivery})
}

fn minutes_ago(minutes: i64) -> String {
    format_seconds(Timestamp::now() - Span::new().minutes(minutes))
}

#[tokio::test]
async fn an_unseen_hand_back_is_announced_with_its_texts_and_recorded() {
    let desk = Desk::new();
    desk.board.write_board(
        "s",
        &board(
            "Work",
            &json!({"pick": hand_back("Pick “one”", &minutes_ago(7))}),
            &json!({}),
        ),
    );
    let _live = desk.live("s");
    drop(desk.start());

    desk.until_announced(1).await;
    assert_eq!(
        desk.calls(),
        [[
            "--app-name=Session board",
            "Work: Claude has not seen your input",
            "You handed back \u{201c}Pick “one”\u{201d} 7 min ago. Claude is working but not \
             watching the board. Tell it in its terminal.",
        ]]
    );
    let reminded = desk.reminded();
    assert_eq!(reminded.len(), 1);
    assert_eq!(reminded[0]["session"], "s");
    assert_eq!(reminded[0]["item"], "pick");
    assert_eq!(reminded[0]["ref"], 3);
    assert_eq!(reminded[0]["input"], "hand_back");
}

#[tokio::test]
async fn a_session_and_an_item_without_titles_are_named_by_their_ids() {
    let desk = Desk::new();
    desk.board.write_board(
        "s",
        &json!({
            "version": 1, "seq": 10, "session": {},
            "items": {"pick": {"kind": "action", "status": "open",
                "user": {"done": true, "at": LONG_AGO, "seq": 3}}},
            "deliveries": {},
        }),
    );
    let _live = desk.live("s");
    drop(desk.start());

    desk.until_announced(1).await;
    let call = &desk.calls()[0];
    assert_eq!(call[1], "s: Claude has not seen your input");
    assert!(call[2].starts_with("You handed back \u{201c}pick\u{201d} "));
}

#[tokio::test]
async fn a_session_is_named_by_its_displayed_title() {
    let desk = Desk::new();
    desk.board
        .write_board("s", &board("Own", &json!({}), &json!({})));
    let _live = desk.live("s");
    let project = desk.board.path("projects/-home-user-project");
    fs::create_dir_all(&project).expect("project directory");
    fs::write(
        project.join("s.jsonl"),
        format!(
            "{}\n",
            json!({"type": "custom-title", "customTitle": "Renamed", "sessionId": "s"})
        ),
    )
    .expect("transcript");
    drop(desk.start());

    // The input is handed back only once the title is shown, as one handed back earlier would be
    // announced before the transcript was read.
    for _ in 0..400 {
        let view = desk.board.get("/api/sessions/s").await.json();
        if view["displayedTitle"] == "Renamed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(
        desk.board.get("/api/sessions/s").await.json()["displayedTitle"],
        "Renamed"
    );
    desk.board.write_board("s", &waiting("Own"));

    desk.until_announced(1).await;
    assert_eq!(
        desk.calls()[0][1],
        "Renamed: Claude has not seen your input"
    );
}

#[tokio::test]
async fn an_input_is_announced_once_however_often_the_boards_are_checked() {
    let desk = Desk::new();
    desk.board.write_board("s", &waiting("Work"));
    let _live = desk.live("s");
    drop(desk.start());

    desk.until_announced(1).await;
    tokio::time::sleep(SEVERAL_CHECKS).await;

    assert_eq!(desk.calls().len(), 1);
    assert_eq!(desk.reminded().len(), 1);
}

#[tokio::test]
async fn only_input_that_may_be_unseen_on_a_live_session_is_announced() {
    let desk = Desk::new();
    let waiting_for = |title: &str, deliveries: &Value| {
        board(
            title,
            &json!({"pick": hand_back("Pick one", LONG_AGO)}),
            deliveries,
        )
    };
    let write = |sid: &str, board: &Value| desk.board.write_board(sid, board);

    write("announced", &waiting("announced"));
    write(
        "silent",
        &waiting_for(
            "silent",
            &delivery(&json!({"count": 1, "watcher": "w", "at": 0})),
        ),
    );
    write(
        "archived",
        &json!({"version": 1, "seq": 1,
            "session": {"title": "archived", "archived": true},
            "items": {"pick": hand_back("Pick one", LONG_AGO)}, "deliveries": {}}),
    );
    write(
        "shown",
        &waiting_for("shown", &delivery(&json!({"shown": true}))),
    );
    write(
        "confirmed",
        &waiting_for("confirmed", &delivery(&json!({"confirmed": true}))),
    );
    write(
        "taken",
        &waiting_for(
            "taken",
            &delivery(&json!({"count": 1, "outcome": "reported", "watcher": "w"})),
        ),
    );
    write(
        "watched",
        &waiting_for("watched", &delivery(&json!({"count": 2, "watcher": "w"}))),
    );
    write(
        "recent",
        &board(
            "recent",
            // Not overdue, however long the test takes.
            &json!({"pick": hand_back("Pick one", &minutes_ago(-60))}),
            &json!({}),
        ),
    );
    write("offline", &waiting("offline"));
    write(
        "deploy",
        &board(
            "deploy",
            &json!({"ship": {"kind": "deploy", "status": "open", "deployState": "requested",
                "requestSeq": 4, "url": "https://github.com/acmegroup/shop/pull/1"}}),
            &json!({}),
        ),
    );
    let lives: Vec<_> = [
        "announced",
        "silent",
        "archived",
        "shown",
        "confirmed",
        "taken",
        "watched",
        "recent",
        "deploy",
    ]
    .map(|sid| desk.live(sid))
    .into();
    drop(desk.start());

    desk.until_announced(2).await;
    tokio::time::sleep(SEVERAL_CHECKS).await;

    let mut announced = desk.announced();
    announced.sort();
    assert_eq!(announced, ["announced", "silent"]);
    drop(lives);
}

#[tokio::test]
async fn a_board_that_cannot_be_checked_is_logged_once_and_the_others_are_still_checked() {
    capture_logs();
    let desk = Desk::new();
    desk.board.write_board("good", &waiting("good"));
    desk.board.write_board(
        "unchecked-board",
        &board(
            "odd",
            &json!({"pick": hand_back("Pick one", "yesterday-ish")}),
            &json!({}),
        ),
    );
    let _good = desk.live("good");
    drop(desk.start());

    desk.until_announced(1).await;
    tokio::time::sleep(SEVERAL_CHECKS).await;

    let log = logged();
    let marker = "cannot check the board of session unchecked-board for overdue input:\n";
    assert_eq!(log.matches(marker).count(), 1, "{log}");
    assert!(
        log.contains(&format!(
            "{marker}\"yesterday-ish\" is not an ISO 8601 timestamp"
        )),
        "{log}"
    );
}

#[tokio::test]
async fn nothing_is_reminded_while_reminders_are_off() {
    let desk = Desk::reminding_after(None);
    desk.board.write_board("s", &waiting("Work"));
    let _live = desk.live("s");

    let _titles_only = desk.start().expect("the titles are kept");
    tokio::time::sleep(SEVERAL_CHECKS).await;
    assert_eq!(desk.calls(), Vec::<Vec<String>>::new());
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn the_background_task_ends_when_the_server_is_asked_to_stop() {
    let desk = Desk::new();
    let task = desk.start().expect("reminders are on");
    assert!(!task.is_finished());

    desk.board.app.shutdown().cancel();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the task stops")
        .expect("without a panic");
}

#[tokio::test]
async fn input_for_typed_delivery_is_not_announced_while_that_of_another_session_is() {
    let desk = Desk::new();
    let mut sent = waiting("Sent");
    sent["deliveries"] = delivery(&json!({"typed": "sent", "typedAt": 1.0}));
    let mut boards = [("due", waiting("Due")), ("sent", sent)];
    for (sid, board) in &mut boards {
        board["link"] = json!({
            "name": *sid, "programPid": 48211, "location": "host", "cwd": "/work",
            "takesDeliveries": true,
        });
        desk.board.write_board(sid, board);
    }
    desk.board.write_board("other", &waiting("Other"));
    let _live = ["due", "sent", "other"].map(|sid| desk.live(sid));
    drop(desk.start());

    desk.until_announced(1).await;
    tokio::time::sleep(SEVERAL_CHECKS).await;

    assert_eq!(desk.announced(), ["Other"]);
    let typed = desk.board.read_board("due")["deliveries"]["pick"]["typed"].clone();
    assert_eq!(typed, "failed", "its session host does not exist");
}
