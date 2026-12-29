//! What the page's pictures draw in a stand-in for a desktop terminal:
//! `web/tests/fixtures/tag-edge.json`, the bytes a desktop viewer of a made-up session is sent.

use std::fs;

use serde_json::{Map, Value, json};

use super::*;

const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/tests/fixtures/tag-edge.json"
);
const WRITE: &str = "WRITE_PAYLOAD_SAMPLES";
const WRITE_COMMAND: &str = "WRITE_PAYLOAD_SAMPLES=1 cargo nextest run --locked --workspace \
     -E 'package(board-session-host) and test(tag_edge::fixture)'";

/// Small enough for the page's terminal to show all of it, on a phone too.
const DRAWN_FOR: Size = Size { cols: 44, rows: 14 };

/// A few lines of a session, the last of which leaves the cursor inside its row.
const LINES: &str = concat!(
    "\x1b[1;36m>\x1b[0m Add online renewals to the desk\r\n",
    "\r\n",
    "\x1b[32m●\x1b[0m I will look at the loans first.\r\n",
    "\r\n",
    "\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(loans/record.py)\r\n",
    "  \x1b[2m⎿  Read 84 lines\x1b[0m\r\n",
    "\r\n",
    "\x1b[32m●\x1b[0m \x1b[1mBash\x1b[0m(python -m pytest loans)\r\n",
    "  \x1b[2m⎿\x1b[0m  \x1b[32m12 passed\x1b[0m, \x1b[33m1 skipped\x1b[0m\r\n",
    "\r\n",
    "\x1b[33m✻\x1b[0m Waiting for your answer.\r\n",
    "\r\n",
    "> ",
);

/// A program that takes the whole screen: the alternate screen, a frame to its last column and row.
fn full_screen(rows: u16) -> String {
    let inner = usize::from(DRAWN_FOR.cols) - 2;
    let rule = "─".repeat(inner);
    let listed = [
        "Branch          On loan    Overdue",
        "Central             412         17",
        "Riverside           168          4",
        "Station Road         95          9",
    ];
    let width = inner - 2;
    let sides = (2..rows)
        .map(|row| {
            let text = listed.get(usize::from(row - 2)).copied().unwrap_or("");
            format!("\x1b[{row};1H\x1b[36m│\x1b[0m  {text:<width$}\x1b[36m│\x1b[0m")
        })
        .collect::<Vec<_>>()
        .concat();
    format!(
        "\x1b[?1049h\x1b[H\x1b[36m┌{rule}┐\x1b[0m{sides}\
         \x1b[{rows};1H\x1b[36m└{rule}┘\x1b[0m\x1b[7;3H"
    )
}

/// What a desktop viewer of a session tagged `tag` is sent once the session has written what
/// `program` gives for the rows it is told of.
async fn sent_to_a_desktop_viewer(tag: SessionTag, program: impl Fn(u16) -> String) -> Value {
    let mut stage = stage_of(SessionKind::Claude, None, false);
    super::tag(&mut stage, Some(tag)).await;
    let mut viewer = Viewer::desktop(&mut stage, DRAWN_FOR).await;
    let told = stage.session.size;
    assert_eq!((told.cols, told.rows), (DRAWN_FOR.cols, DRAWN_FOR.rows - 1));
    print(&mut stage, program(told.rows));

    let terminal = viewer.terminal(DRAWN_FOR).await;
    assert_line(terminal.screen(), tag);
    assert_shows_session(terminal.screen(), &stage);

    // A terminal that starts afresh needs nothing from before the last reset.
    let start = viewer
        .log
        .iter()
        .rposition(|message| matches!(message, Message::Resync))
        .map_or(0, |reset| reset + 1);
    let bytes: Vec<u8> = viewer.log[start..]
        .iter()
        .filter_map(|message| match message {
            Message::Output(bytes) | Message::Snapshot(bytes) => Some(bytes.as_slice()),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    Value::String(String::from_utf8(bytes).unwrap())
}

#[tokio::test]
async fn the_stand_in_terminal_of_the_pictures_is_sent_what_a_desktop_viewer_is() {
    let mut sent = Map::new();
    for tag in SessionTag::ALL {
        let bytes = sent_to_a_desktop_viewer(tag, |_| LINES.to_owned()).await;
        sent.insert(tag.word().to_owned(), bytes);
    }
    let bytes = sent_to_a_desktop_viewer(SessionTag::Teal, full_screen).await;
    sent.insert("full-screen".to_owned(), bytes);
    let fixture = json!({
        "cols": DRAWN_FOR.cols,
        "rows": DRAWN_FOR.rows,
        "sent": sent,
    });
    let made = serde_json::to_string_pretty(&fixture).unwrap() + "\n";

    if std::env::var(WRITE).is_ok_and(|value| value == "1") {
        fs::write(FILE, made).unwrap();
        return;
    }
    let held = fs::read_to_string(FILE).unwrap_or_default();
    assert!(
        held == made,
        "web/tests/fixtures/tag-edge.json differs from what a desktop viewer is sent. If the \
         change is meant, write it again from the root:\n{WRITE_COMMAND}"
    );
}
