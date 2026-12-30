use serde_json::{Value as Json, json};

use crate::shell::{Entry, Shell, answer, group, session, trouble};

struct Panel {
    shell: Shell,
    reader: Entry,
    entry: Entry,
}

impl Panel {
    fn with(shell: Shell) -> Self {
        let reader = shell.start("reader.luau");
        let entry = shell.start("sessions.luau");
        entry.call("onOpen");
        Self {
            shell,
            reader,
            entry,
        }
    }

    /// An open panel for which this document was read.
    fn showing(document: &Json) -> Self {
        let panel = Self::with(Shell::new());
        panel.shell.prints(document);
        panel
    }

    fn texts(&self) -> Vec<String> {
        self.shell
            .panel()
            .texts()
            .into_iter()
            .map(ToOwned::to_owned)
            .collect()
    }

    fn shows(&self, text: &str) -> bool {
        self.shell.panel().shows(text)
    }
}

fn quiet_sessions(count: usize) -> Vec<Json> {
    (1..=count)
        .map(|number| session(&format!("Quiet {number}"), 0))
        .collect()
}

#[test]
fn the_groups_stand_in_the_order_of_the_document_with_quiet_sessions_last() {
    let panel = Panel::showing(&answer(
        3,
        &[
            group(
                "waiting",
                "Waiting for you",
                &[session("Tidy the script", 2)],
            ),
            group(
                "running",
                "Running",
                &[session("Count the pages", 0), session("Sort the shelf", 1)],
            ),
            group("paused", "Paused", &[session("Paint the door", 0)]),
        ],
    ));

    assert_eq!(
        panel.texts(),
        [
            "agent-board",
            "3",
            "Waiting for you",
            "Tidy the script",
            "State of Tidy the script",
            "2",
            "Running",
            "Sort the shelf",
            "State of Sort the shelf",
            "1",
            "Count the pages",
            "State of Count the pages",
            "Paused",
            "Paint the door",
            "State of Paint the door",
            "Open the board",
        ]
    );
}

#[test]
fn up_to_five_quiet_sessions_are_listed() {
    let panel = Panel::showing(&answer(
        0,
        &[group("running", "Running", &quiet_sessions(5))],
    ));

    assert!(panel.shows("Quiet 1"));
    assert!(panel.shows("Quiet 5"));
    assert!(!panel.texts().iter().any(|text| text.contains("more")));
}

#[test]
fn more_quiet_sessions_fold_into_one_line_that_a_press_opens() {
    let mut sessions = quiet_sessions(6);
    sessions.push(session("Sort the shelf", 1));
    let panel = Panel::showing(&answer(1, &[group("running", "Running", &sessions)]));
    assert!(panel.shows("Sort the shelf"));
    assert!(!panel.shows("Quiet 1"));
    assert!(panel.shows("6 more running"));

    panel.shell.panel().press("6 more running");
    assert!(panel.shows("Quiet 1"));
    assert!(panel.shows("Quiet 6"));
    assert!(!panel.shows("6 more running"));

    panel.entry.call("onClose");
    panel.entry.call("onOpen");
    assert!(panel.shows("6 more running"));
}

#[test]
fn quiet_sessions_of_several_groups_fold_into_one_line() {
    let panel = Panel::showing(&answer(
        0,
        &[
            group("running", "Running", &quiet_sessions(4)),
            group("paused", "Paused", &quiet_sessions(3)),
        ],
    ));
    assert!(panel.shows("7 more sessions"));
    assert!(!panel.shows("Running"));
    assert!(!panel.shows("Paused"));

    let panel = Panel::showing(&answer(0, &[group("paused", "Paused", &quiet_sessions(7))]));
    assert!(panel.shows("7 more paused"));
}

#[test]
fn a_silenced_session_is_quiet_with_a_grey_count() {
    let mut silenced = session("Water the plants", 2);
    silenced["silenced"] = json!(true);
    let sessions = [session("Tidy the script", 1), silenced];
    let panel = Panel::showing(&answer(
        1,
        &[group("waiting", "Waiting for you", &sessions)],
    ));

    let drawn = panel.shell.panel();
    let loud = drawn.session("Tidy the script");
    assert_eq!(loud.count_fill(), Some("#f0a020"));
    assert!(loud.props.contains_key("fill"));
    let quiet = drawn.session("Water the plants");
    assert_eq!(quiet.count_fill(), Some("on_surface_variant/0.2"));
    assert!(!quiet.props.contains_key("fill"));
}

#[test]
fn what_a_newer_board_adds_does_not_stop_the_list() {
    let mut known = session("Tidy the script", 1);
    known["mood"] = json!({ "color": "blue" });
    let mut document = answer(
        2,
        &[
            group("waiting", "Waiting for you", &[known]),
            group("dreaming", "Dreaming", &[session("Count the sheep", 1)]),
        ],
    );
    document["version"] = json!(2);
    document["weather"] = json!(["sun"]);
    let panel = Panel::showing(&document);

    assert!(panel.shows("Tidy the script"));
    assert!(panel.shows("Dreaming"));
    assert!(panel.shows("Count the sheep"));
}

#[test]
fn a_line_stands_in_place_of_the_list_where_there_is_none() {
    for (document, line) in [
        (answer(0, &[]), "No live sessions"),
        (trouble("unreachable"), "agent-board cannot be reached"),
        (
            trouble("older board"),
            "The board is older than this widget: restart it",
        ),
    ] {
        let panel = Panel::showing(&document);
        assert!(panel.shows(line), "{line}");
        assert!(panel.shows("Open the board"), "{line}");
    }
}

#[test]
fn trouble_without_an_address_offers_no_board_to_open() {
    let mut document = trouble("unreachable");
    document
        .as_object_mut()
        .expect("the document is an object")
        .remove("boardUrl");
    let panel = Panel::showing(&document);

    assert!(panel.shows("agent-board cannot be reached"));
    assert!(!panel.shows("Open the board"));
}

#[test]
fn a_command_that_is_not_there_is_named() {
    let shell = Shell::new();
    shell.has_programs(&[]);
    let panel = Panel::with(shell);
    panel.reader.call("update");

    assert_eq!(
        panel.texts(),
        ["agent-board", "The agent-board command was not found"]
    );
}

#[test]
fn nothing_but_the_reading_is_named_before_the_first_document() {
    let panel = Panel::with(Shell::new());

    assert_eq!(panel.texts(), ["agent-board", "Reading agent-board"]);
}

#[test]
fn a_widget_of_another_version_than_the_board_says_how_to_renew_it() {
    let older = "This widget is older than the board. Run: agent-board noctalia install";
    for (installed, says_so) in [("1.0.0", false), ("0.9.0", true)] {
        let shell = Shell::new();
        shell.install("agent-board", installed);
        let panel = Panel::with(shell);
        panel.shell.prints(&answer(0, &[]));

        assert_eq!(panel.shows(older), says_so, "installed {installed}");
    }
}

#[test]
fn a_press_on_a_session_opens_it_and_closes_the_panel() {
    let sessions = [session("Tidy the script", 1)];
    let panel = Panel::showing(&answer(
        1,
        &[group("waiting", "Waiting for you", &sessions)],
    ));
    panel.shell.panel().press("Tidy the script");

    assert_eq!(
        panel.shell.last_run(),
        ["xdg-open", "http://board.example/#tidy-the-script"]
    );
    assert!(panel.shell.panel_was_closed());
}

#[test]
fn the_button_opens_the_board() {
    let panel = Panel::showing(&answer(0, &[]));
    panel.shell.panel().press("Open the board");

    assert_eq!(
        panel.shell.last_run(),
        ["xdg-open", "http://board.example/"]
    );
}

#[test]
fn an_address_that_is_not_http_cannot_be_pressed() {
    let mut elsewhere = session("Tidy the script", 1);
    elsewhere["url"] = json!("--help");
    let mut document = answer(1, &[group("waiting", "Waiting for you", &[elsewhere])]);
    document["boardUrl"] = json!("javascript:alert(1)");
    let panel = Panel::showing(&document);

    let drawn = panel.shell.panel();
    assert!(!drawn.session("Tidy the script").is_pressable());
    assert!(!drawn.shows("Open the board"));
}

#[test]
fn an_open_panel_follows_the_readings() {
    let panel = Panel::showing(&answer(0, &[]));
    panel.reader.call("update");
    let sessions = [session("Tidy the script", 1)];
    panel.shell.prints(&answer(
        1,
        &[group("waiting", "Waiting for you", &sessions)],
    ));

    assert!(panel.shows("Tidy the script"));
}
