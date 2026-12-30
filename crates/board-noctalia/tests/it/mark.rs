#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use board_noctalia::PLUGIN_ID;
use serde_json::{Value as Json, json};

use crate::shell::{Entry, Node, Shell, answer, plugin_file, trouble};

struct Bar {
    shell: Shell,
    reader: Entry,
    mark: Entry,
}

impl Bar {
    fn with(shell: Shell) -> Self {
        let reader = shell.start("reader.luau");
        let mark = shell.start("mark.luau");
        Self {
            shell,
            reader,
            mark,
        }
    }

    /// A bar on which this document was read.
    fn showing(shell: Shell, document: &Json) -> Self {
        let bar = Self::with(shell);
        bar.shell.prints(document);
        bar
    }

    fn fails_once(&self) {
        self.reader.call("update");
        self.shell.ends_with(1, "", false);
    }

    fn glyph(&self) -> Node {
        self.shell.bar().only("glyph").clone()
    }

    fn is_struck_out(&self) -> bool {
        self.glyph().props["name"] == "layout-off"
    }

    fn is_the_plugins_icon(&self) -> bool {
        self.glyph().props["name"] == plugin_icon()
    }

    fn opacity(&self) -> f64 {
        self.glyph().props["opacity"]
            .as_f64()
            .expect("the opacity is a number")
    }

    /// `None` is the color of the bar's icons.
    fn mark_color(&self) -> Option<Json> {
        self.glyph().props.get("color").cloned()
    }

    /// `None` is the color of the bar's text.
    fn number_color(&self) -> Option<Json> {
        self.shell.bar().only("label").props.get("color").cloned()
    }
}

fn plugin_icon() -> String {
    let manifest: toml::Table = plugin_file("plugin.toml")
        .parse()
        .expect("the manifest parses");
    manifest["icon"]
        .as_str()
        .expect("the plugin has an icon")
        .to_owned()
}

fn with_count_color(value: &str) -> Shell {
    let shell = Shell::new();
    shell.set("count_color", json!(value));
    shell
}

/// A bar in each state the mark can show, with this color of the count.
fn every_state(count_color: &str) -> Vec<Bar> {
    let mut bars = vec![Bar::with(with_count_color(count_color))];
    bars.extend(
        [
            answer(0, &[]),
            answer(1, &[]),
            answer(100, &[]),
            trouble("unreachable"),
            trouble("older board"),
        ]
        .iter()
        .map(|document| Bar::showing(with_count_color(count_color), document)),
    );

    let failing = Bar::showing(with_count_color(count_color), &answer(3, &[]));
    failing.fails_once();
    failing.fails_once();
    bars.push(failing);
    bars
}

#[test]
fn the_mark_is_dimmed_until_the_first_reading() {
    let bar = Bar::with(Shell::new());

    assert!(bar.opacity() < 0.5);
    assert!(bar.is_the_plugins_icon());
    assert_eq!(bar.shell.bar().texts(), Vec::<&str>::new());
    assert_eq!(bar.shell.tooltip(), "Reading agent-board");
}

#[test]
fn the_mark_is_quiet_without_a_number_when_nothing_waits() {
    let bar = Bar::showing(Shell::new(), &answer(0, &[]));

    assert!(bar.shell.is_visible());
    assert_eq!(bar.opacity(), 1.0);
    assert!(bar.is_the_plugins_icon());
    assert_eq!(bar.shell.bar().texts(), Vec::<&str>::new());
    assert_eq!(bar.shell.tooltip(), "Nothing waits for you");
}

#[test]
fn the_number_of_waiting_items_stands_beside_the_mark() {
    for (total, shown) in [(1, "1"), (99, "99"), (100, "99+")] {
        let bar = Bar::showing(Shell::new(), &answer(total, &[]));

        assert_eq!(bar.shell.bar().texts(), [shown]);
        assert_eq!(bar.opacity(), 1.0);
        assert!(bar.is_the_plugins_icon());
        assert_eq!(bar.shell.tooltip(), format!("{total} waiting for you"));
    }
}

#[test]
fn the_number_has_the_color_that_is_set() {
    let bar = Bar::showing(Shell::new(), &answer(2, &[]));
    assert_eq!(bar.number_color(), Some(json!("primary")));

    let bar = Bar::showing(with_count_color("plain"), &answer(2, &[]));
    assert_eq!(bar.number_color(), bar.mark_color());
}

#[test]
fn a_color_stored_by_an_earlier_version_is_the_default() {
    let default = Bar::showing(Shell::new(), &answer(2, &[])).number_color();
    for stored in ["amber", "accent"] {
        let bar = Bar::showing(with_count_color(stored), &answer(2, &[]));
        assert_eq!(bar.number_color(), default, "{stored}");
    }
}

#[test]
fn the_bar_holds_no_picture_no_fill_and_no_fixed_color() {
    for count_color in ["theme", "plain"] {
        for bar in every_state(count_color) {
            for node in bar.shell.bar().all() {
                assert_ne!(node.kind, "image");
                assert_eq!(node.props.get("fill"), None);
                let color = node.props.get("color").and_then(Json::as_str);
                assert!(
                    !color.is_some_and(|color| color.starts_with('#')),
                    "{color:?} is no color of the theme"
                );
            }
        }
    }
}

#[test]
fn the_mark_has_the_bars_color_in_every_state() {
    for count_color in ["theme", "plain"] {
        for bar in every_state(count_color) {
            assert_eq!(bar.mark_color(), None);
        }
    }
}

#[test]
fn one_failed_reading_changes_nothing_and_two_in_a_row_are_trouble() {
    let bar = Bar::showing(Shell::new(), &answer(3, &[]));
    bar.fails_once();
    assert_eq!(bar.shell.bar().texts(), ["3"]);
    assert_eq!(bar.shell.tooltip(), "3 waiting for you");

    bar.fails_once();
    assert!(bar.is_struck_out());
    assert!(bar.opacity() < 0.5);
    assert_eq!(bar.shell.bar().texts(), Vec::<&str>::new());
    assert_eq!(bar.shell.tooltip(), "agent-board cannot be reached");

    bar.reader.call("update");
    bar.shell.prints(&answer(3, &[]));
    bar.fails_once();
    assert_eq!(bar.shell.bar().texts(), ["3"]);
}

#[test]
fn a_board_in_trouble_strikes_the_mark_out() {
    for (state, tooltip) in [
        ("unreachable", "agent-board cannot be reached"),
        (
            "older board",
            "The board is older than this widget: restart it",
        ),
    ] {
        let bar = Bar::showing(Shell::new(), &trouble(state));

        assert!(bar.is_struck_out());
        assert!(bar.opacity() < 0.5);
        assert_eq!(bar.shell.bar().texts(), Vec::<&str>::new());
        assert_eq!(bar.shell.tooltip(), tooltip);
    }
}

#[test]
fn hide_at_zero_hides_the_mark_at_zero_only() {
    let hiding = || {
        let shell = Shell::new();
        shell.set("hide_at_zero", json!(true));
        shell
    };

    assert!(Bar::with(hiding()).shell.is_visible());
    let bar = Bar::showing(hiding(), &answer(0, &[]));
    assert!(!bar.shell.is_visible());
    bar.fails_once();
    bar.fails_once();
    assert!(bar.shell.is_visible());
    for document in [
        answer(1, &[]),
        trouble("unreachable"),
        trouble("older board"),
    ] {
        assert!(Bar::showing(hiding(), &document).shell.is_visible());
    }
}

#[test]
fn the_number_stands_below_the_mark_on_a_vertical_bar() {
    let bar = Bar::showing(Shell::new(), &answer(4, &[]));
    assert_eq!(bar.shell.bar().kind, "row");

    let shell = Shell::new();
    shell.has_a_vertical_bar();
    let bar = Bar::showing(shell, &answer(4, &[]));
    let tree = bar.shell.bar();
    let kinds: Vec<_> = tree.all().iter().map(|node| node.kind.as_str()).collect();
    assert_eq!(kinds, ["column", "glyph", "label"]);
    assert_eq!(tree.texts(), ["4"]);
}

#[test]
fn a_press_toggles_the_panel() {
    let bar = Bar::with(Shell::new());
    bar.mark.call("onClick");

    assert_eq!(bar.shell.toggled(), [format!("{PLUGIN_ID}:sessions")]);
}

#[test]
fn a_right_press_opens_the_board_where_its_address_is_known() {
    let bar = Bar::with(Shell::new());
    let runs = bar.shell.runs();
    bar.mark.call("onRightClick");
    assert_eq!(bar.shell.runs(), runs);

    bar.shell.prints(&trouble("unreachable"));
    bar.mark.call("onRightClick");
    assert_eq!(bar.shell.last_run(), ["xdg-open", "http://board.example/"]);
}

#[test]
fn trouble_without_an_address_is_drawn_as_any_other_and_opens_nothing() {
    let mut document = trouble("unreachable");
    document
        .as_object_mut()
        .expect("the document is an object")
        .remove("boardUrl");
    let bar = Bar::showing(Shell::new(), &document);

    assert!(bar.is_struck_out());
    assert!(bar.opacity() < 0.5);
    assert_eq!(bar.shell.bar().texts(), Vec::<&str>::new());
    assert_eq!(bar.shell.tooltip(), "agent-board cannot be reached");
    let runs = bar.shell.runs();
    bar.mark.call("onRightClick");
    assert_eq!(bar.shell.runs(), runs);
}

#[test]
fn an_address_that_is_not_http_is_never_opened() {
    let mut document = answer(0, &[]);
    document["boardUrl"] = json!("file:///tmp/board.html");
    let bar = Bar::showing(Shell::new(), &document);
    let runs = bar.shell.runs();
    bar.mark.call("onRightClick");

    assert_eq!(bar.shell.runs(), runs);
}
