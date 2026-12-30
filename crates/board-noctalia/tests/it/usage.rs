#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fmt::Write as _;

use serde_json::{Value as Json, json};

use crate::shell::{Entry, Node, Shell, answer, group, session, trouble};

const SETTINGS: [&str; 3] = ["full", "short", "off"];
const TITLE: &str = "Claude subscriptions";

struct Widget {
    shell: Shell,
    reader: Entry,
}

impl Widget {
    /// The mark and the open panel, before anything was read.
    fn with(shell: Shell) -> Self {
        let reader = shell.start("reader.luau");
        shell.start("mark.luau");
        shell.start("sessions.luau").call("onOpen");
        Self { shell, reader }
    }

    fn showing(shell: Shell, document: &Json) -> Self {
        let widget = Self::with(shell);
        widget.shell.prints(document);
        widget
    }

    fn fails_once(&self) {
        self.reader.call("update");
        self.shell.ends_with(1, "", false);
    }

    /// What the bar shows: the tree, the tooltip and whether it is there.
    fn on_the_bar(&self) -> (String, String, bool) {
        (
            outline(&self.shell.bar()),
            self.shell.tooltip(),
            self.shell.is_visible(),
        )
    }

    fn bar_texts(&self) -> Vec<String> {
        owned(&self.shell.bar())
    }

    fn panel_texts(&self) -> Vec<String> {
        owned(&self.shell.panel())
    }
}

fn owned(node: &Node) -> Vec<String> {
    node.texts().into_iter().map(ToOwned::to_owned).collect()
}

fn outline(node: &Node) -> String {
    fn add(node: &Node, depth: usize, text: &mut String) {
        write!(text, "{}{}", "  ".repeat(depth), node.kind).expect("a string can be written to");
        for (name, value) in &node.props {
            write!(text, " {name}={value}").expect("a string can be written to");
        }
        text.push('\n');
        for child in &node.children {
            add(child, depth + 1, text);
        }
    }
    let mut text = String::new();
    add(node, 0, &mut text);
    text
}

fn keyed<'a>(node: &'a Node, key: &str) -> &'a Node {
    node.all()
        .into_iter()
        .find(|node| node.props.get("key") == Some(&json!(key)))
        .unwrap_or_else(|| panic!("nothing has the key {key}"))
}

fn label<'a>(node: &'a Node, text: &str) -> &'a Node {
    node.all()
        .into_iter()
        .find(|node| node.props.get("text") == Some(&json!(text)))
        .unwrap_or_else(|| panic!("nothing shows {text}"))
}

fn set_to(form: &str) -> Shell {
    let shell = Shell::new();
    shell.set("usage_on_bar", json!(form));
    shell
}

fn hiding(form: &str) -> Shell {
    let shell = set_to(form);
    shell.set("hide_at_zero", json!(true));
    shell
}

fn vertical(form: &str) -> Shell {
    let shell = set_to(form);
    shell.has_a_vertical_bar();
    shell
}

fn window(figure: &str, resets: &str) -> Json {
    json!({ "figure": figure, "resets": resets })
}

fn bar_member(five_hour: &str, seven_day: &str, dimmed: bool) -> Json {
    json!({
        "label": "example-one",
        "fiveHour": five_hour,
        "sevenDay": seven_day,
        "dimmed": dimmed,
        "words": "example-one: 5 hours 35%, resets in 2 h 10 min; week 70%",
    })
}

fn usage() -> Json {
    json!({
        "state": "ok",
        "words": "Read 2 min ago",
        "bar": bar_member("35%", "70%", false),
        "accounts": [
            {
                "label": "example-one",
                "active": true,
                "onBar": true,
                "fiveHour": window("35%", "resets in 2 h 10 min"),
                "sevenDay": window("70%", "resets in 3 d 4 h"),
            },
            {
                "label": "example-two",
                "active": true,
                "fiveHour": window("12%", "resets in 4 h"),
                "sevenDay": { "figure": "–" },
            },
            {
                "label": "Account 3",
                "active": false,
                "fiveHour": window("–", "resets in 1 h"),
                "sevenDay": window("8%", "resets in 6 d"),
            },
            {
                "label": "Account 4",
                "fiveHour": window("40%", "resets in 2 h"),
                "sevenDay": window("55%", "resets in 4 d"),
                "words": "not current, 6 h old",
            },
            { "label": "Account 5", "words": "sign in again in cswap" },
        ],
        "accountsLeftOut": 2,
    })
}

fn with_member(mut document: Json, usage: Json) -> Json {
    document["usage"] = usage;
    document
}

fn with_bar(total: u32, bar: Json) -> Json {
    let mut usage = usage();
    usage["bar"] = bar;
    with_member(answer(total, &[]), usage)
}

fn read(total: u32) -> Json {
    with_member(answer(total, &[]), usage())
}

#[test]
fn the_figures_stand_after_the_count_in_the_form_that_is_set() {
    for (form, figures) in [
        ("full", Some("35% (5h)/70% (7d)")),
        ("short", Some("35%/70%")),
        ("off", None),
        ("amber", Some("35% (5h)/70% (7d)")),
    ] {
        let widget = Widget::showing(set_to(form), &read(3));
        let tree = widget.shell.bar();
        let kinds: Vec<_> = tree.all().iter().map(|node| node.kind.as_str()).collect();

        assert_eq!(tree.kind, "row", "{form}");
        let mut expected_kinds = vec!["row", "glyph", "label"];
        let mut expected_texts = vec!["3"];
        if let Some(figures) = figures {
            expected_kinds.push("label");
            expected_texts.push(figures);
        }
        assert_eq!(kinds, expected_kinds, "{form}");
        assert_eq!(widget.bar_texts(), expected_texts, "{form}");
        let plain = Widget::showing(set_to(form), &answer(3, &[])).shell.bar();
        assert_eq!(outline(&tree.children[0]), outline(&plain.children[0]));
        assert_eq!(outline(&tree.children[1]), outline(&plain.children[1]));
    }
}

#[test]
fn an_unknown_figure_is_drawn_as_it_comes() {
    let widget = Widget::showing(Shell::new(), &with_bar(0, bar_member("–", "70%", false)));

    assert_eq!(widget.bar_texts(), ["– (5h)/70% (7d)"]);
}

#[test]
fn the_figures_are_the_bars_own_text_dimmed_where_the_document_says_so() {
    for (dimmed, opacity) in [(false, 1.0), (true, 0.45)] {
        for shell in [set_to("full"), vertical("full")] {
            let widget = Widget::showing(shell, &with_bar(0, bar_member("35%", "70%", dimmed)));
            let tree = widget.shell.bar();
            let labels: Vec<_> = tree
                .all()
                .into_iter()
                .filter(|node| node.kind == "label")
                .collect();

            assert!(!labels.is_empty());
            for label in labels {
                assert_eq!(label.props["opacity"].as_f64(), Some(opacity));
                for name in ["color", "fill", "fontSize", "fontWeight"] {
                    assert_eq!(label.props.get(name), None, "{name}");
                }
            }
            assert_eq!(tree.only("glyph").props["opacity"].as_f64(), Some(1.0));
        }
    }
}

#[test]
fn a_vertical_bar_holds_one_figure_under_the_other() {
    for (form, figures) in [
        ("full", &["35%", "70%"][..]),
        ("short", &["35%", "70%"]),
        ("off", &[]),
    ] {
        let widget = Widget::showing(vertical(form), &read(4));
        let tree = widget.shell.bar();

        assert_eq!(tree.kind, "column");
        assert_eq!(tree.children.len(), 2 + figures.len(), "{form}");
        assert_eq!(tree.children[0].kind, "glyph");
        let mut texts = vec!["4"];
        texts.extend(figures);
        assert_eq!(tree.texts(), texts, "{form}");
    }
}

#[test]
fn a_document_with_nothing_for_the_bar_leaves_it_as_it_was() {
    let documents = [
        None,
        Some(answer(0, &[])),
        Some(answer(1, &[])),
        Some(answer(100, &[])),
        Some(trouble("unreachable")),
        Some(trouble("older board")),
    ];
    let mut without_bar = usage();
    without_bar
        .as_object_mut()
        .expect("the member is an object")
        .remove("bar");
    let mut odd_bar = usage();
    odd_bar["bar"] = json!(7);

    for shell in [set_to, hiding] {
        for document in &documents {
            for member in [&without_bar, &odd_bar, &json!("text")] {
                let widgets = [None, Some(member)].map(|member| {
                    let widget = Widget::with(shell("full"));
                    if let Some(document) = document {
                        let mut document = document.clone();
                        if let Some(member) = member {
                            document["usage"] = member.clone();
                        }
                        widget.shell.prints(&document);
                    }
                    widget
                });
                assert_eq!(widgets[0].on_the_bar(), widgets[1].on_the_bar());
                for widget in &widgets {
                    widget.fails_once();
                    widget.fails_once();
                }
                assert_eq!(widgets[0].on_the_bar(), widgets[1].on_the_bar());
            }
        }
    }
}

#[test]
fn hide_at_zero_leaves_the_figures_alone_on_the_bar() {
    let widget = Widget::showing(hiding("full"), &read(0));
    assert!(widget.shell.is_visible());
    let tree = widget.shell.bar();
    let kinds: Vec<_> = tree.all().iter().map(|node| node.kind.as_str()).collect();
    assert_eq!(kinds, ["row", "label"]);
    assert_eq!(tree.texts(), ["35% (5h)/70% (7d)"]);

    let widget = Widget::showing(hiding("full"), &answer(0, &[]));
    assert!(!widget.shell.is_visible());

    let widget = Widget::showing(hiding("off"), &read(0));
    assert!(!widget.shell.is_visible());

    let widget = Widget::showing(hiding("full"), &read(2));
    assert_eq!(widget.shell.bar().only("glyph").kind, "glyph");
    assert_eq!(widget.bar_texts(), ["2", "35% (5h)/70% (7d)"]);
}

#[test]
fn no_figures_stand_before_a_reading_or_in_trouble() {
    let widget = Widget::with(Shell::new());
    assert_eq!(widget.bar_texts(), Vec::<String>::new());

    for state in ["unreachable", "older board"] {
        let document = with_member(trouble(state), usage());
        let widget = Widget::showing(Shell::new(), &document);
        assert_eq!(widget.bar_texts(), Vec::<String>::new(), "{state}");
        assert!(!widget.shell.tooltip().contains("example-one"), "{state}");
        assert!(!widget.shell.panel().shows(TITLE), "{state}");
    }
}

#[test]
fn one_failed_reading_keeps_the_figures_and_the_second_takes_them() {
    let widget = Widget::showing(Shell::new(), &read(0));
    widget.fails_once();
    assert_eq!(widget.bar_texts(), ["35% (5h)/70% (7d)"]);
    assert!(widget.shell.panel().shows(TITLE));

    widget.fails_once();
    assert_eq!(widget.bar_texts(), Vec::<String>::new());
    assert!(!widget.shell.panel().shows(TITLE));

    let widget = Widget::showing(Shell::new(), &read(0));
    widget.shell.has_programs(&[]);
    widget.reader.call("update");
    widget.reader.call("update");
    assert!(
        widget
            .shell
            .panel()
            .shows("The agent-board command was not found")
    );
    assert_eq!(widget.bar_texts(), Vec::<String>::new());
}

#[test]
fn the_tooltip_goes_on_with_the_words_of_the_bar() {
    let words = "example-one: 5 hours 35%, resets in 2 h 10 min; week 70%";
    for form in SETTINGS {
        for (total, first) in [(0, "Nothing waits for you"), (2, "2 waiting for you")] {
            let widget = Widget::showing(set_to(form), &read(total));
            assert_eq!(
                widget.shell.tooltip(),
                format!("{first}. {words}"),
                "{form}"
            );
        }
    }
}

#[test]
fn the_longest_figures_are_one_label() {
    let widget = Widget::showing(
        Shell::new(),
        &with_bar(0, bar_member("999%", "999%", false)),
    );
    let tree = widget.shell.bar();
    let text = tree.only("label").props["text"]
        .as_str()
        .expect("the label has a text");

    assert_eq!(text, "999% (5h)/999% (7d)");
    assert_eq!(text.chars().count(), 19);
}

#[test]
fn the_panel_lists_every_subscription_after_the_sessions() {
    let sessions = [session("Tidy the script", 1)];
    let document = with_member(
        answer(1, &[group("waiting", "Waiting for you", &sessions)]),
        usage(),
    );
    for form in SETTINGS {
        let widget = Widget::showing(set_to(form), &document);
        let panel = widget.shell.panel();

        assert_eq!(
            widget.panel_texts(),
            [
                "agent-board",
                "1",
                "Waiting for you",
                "Tidy the script",
                "State of Tidy the script",
                "1",
                TITLE,
                "Read 2 min ago",
                "example-one",
                "active",
                "5 hours",
                "35%",
                "resets in 2 h 10 min",
                "Week",
                "70%",
                "resets in 3 d 4 h",
                "example-two",
                "active",
                "5 hours",
                "12%",
                "resets in 4 h",
                "Week",
                "–",
                "Account 3",
                "5 hours",
                "–",
                "resets in 1 h",
                "Week",
                "8%",
                "resets in 6 d",
                "Account 4",
                "5 hours",
                "40%",
                "resets in 2 h",
                "Week",
                "55%",
                "resets in 4 d",
                "not current, 6 h old",
                "Account 5",
                "sign in again in cswap",
                "2 more not listed",
                "Open the board",
            ],
            "{form}"
        );
        let [_, scroll, button] = &panel.children[..] else {
            panic!("a head, the list and a button");
        };
        assert_eq!(scroll.kind, "scroll");
        assert_eq!(button.kind, "button");
        let last = scroll.children.last().expect("the list has a section");
        assert_eq!(last.props["key"], "usage");
    }
}

#[test]
fn the_account_on_the_bar_alone_is_stronger() {
    let widget = Widget::showing(Shell::new(), &read(0));
    let panel = widget.shell.panel();

    assert_eq!(label(&panel, "example-one").props["fontWeight"], "semibold");
    for other in ["example-two", "Account 3", "Account 4", "Account 5"] {
        assert_eq!(
            label(&panel, other).props.get("fontWeight"),
            None,
            "{other}"
        );
    }
    assert_eq!(label(&panel, "active").props["color"], "primary");
    let widths = |key| {
        keyed(&panel, key)
            .all()
            .into_iter()
            .filter_map(|node| node.props.get("width"))
            .count()
    };
    assert_eq!(widths("account-1"), 4, "a name and a figure in two rows");
    assert_eq!(widths("account-5"), 0);
}

#[test]
fn without_sessions_the_subscriptions_follow_the_line_that_says_so() {
    let widget = Widget::showing(Shell::new(), &read(0));
    let panel = widget.shell.panel();
    let scroll = panel.only("scroll");

    assert_eq!(scroll.texts()[..2], ["No live sessions", TITLE]);

    let widget = Widget::showing(Shell::new(), &answer(0, &[]));
    assert_eq!(
        widget.panel_texts(),
        ["agent-board", "0", "No live sessions", "Open the board"]
    );
    let panel = widget.shell.panel();
    assert!(panel.all().iter().all(|node| node.kind != "scroll"));
}

#[test]
fn a_document_without_the_member_has_no_section() {
    let sessions = [session("Tidy the script", 1)];
    let widget = Widget::showing(
        Shell::new(),
        &answer(1, &[group("waiting", "Waiting for you", &sessions)]),
    );

    assert!(!widget.shell.panel().shows(TITLE));
}

#[test]
fn a_reading_without_accounts_says_only_why() {
    let usage = json!({
        "state": "no_accounts",
        "words": "No subscription to show",
        "accounts": [],
        "accountsLeftOut": 0,
    });
    let widget = Widget::showing(Shell::new(), &with_member(answer(0, &[]), usage));

    assert_eq!(
        widget.panel_texts(),
        [
            "agent-board",
            "0",
            "No live sessions",
            TITLE,
            "No subscription to show",
            "Open the board",
        ]
    );
}

#[test]
fn a_label_is_drawn_as_it_is_on_one_line() {
    let long = "example-one ".repeat(40);
    for name in ["<b>example-one</b> &amp; <span size=\"99\">", long.as_str()] {
        let mut usage = usage();
        usage["accounts"][0]["label"] = json!(name);
        let widget = Widget::showing(Shell::new(), &with_member(answer(0, &[]), usage));
        let panel = widget.shell.panel();

        assert_eq!(label(&panel, name).props["maxLines"], 1);
    }
}

#[test]
fn nothing_of_the_computer_is_shown() {
    let documents = [
        read(0),
        read(3),
        with_bar(0, bar_member("999%", "–", true)),
        with_member(trouble("unreachable"), usage()),
        answer(0, &[]),
        trouble("older board"),
    ];
    for form in SETTINGS {
        for document in &documents {
            for shell in [set_to(form), vertical(form)] {
                let widget = Widget::showing(shell, document);
                let mut texts = widget.bar_texts();
                texts.extend(widget.panel_texts());
                texts.push(widget.shell.tooltip());

                for text in texts {
                    assert!(!text.contains("CPU"), "{text}");
                    assert!(!text.to_lowercase().contains("memory"), "{text}");
                    assert!(!text.contains("RAM"), "{text}");
                }
            }
        }
    }
}

#[test]
fn the_drawn_trees_of_a_made_up_document() {
    let sessions = [session("Tidy the script", 1)];
    let document = with_member(
        answer(1, &[group("waiting", "Waiting for you", &sessions)]),
        usage(),
    );
    let dimmed = with_bar(1, bar_member("35%", "70%", true));
    let no_figures = answer(1, &[]);
    for (name, shell, document, figures) in [
        (
            "full",
            set_to("full"),
            &document,
            &["35% (5h)/70% (7d)"][..],
        ),
        ("short", set_to("short"), &document, &["35%/70%"]),
        ("hidden", set_to("off"), &document, &[]),
        ("vertical", vertical("full"), &document, &["35%", "70%"]),
        ("dimmed", set_to("full"), &dimmed, &["35% (5h)/70% (7d)"]),
        ("no figures", set_to("full"), &no_figures, &[]),
    ] {
        let widget = Widget::showing(shell, document);
        let (tree, tooltip, visible) = widget.on_the_bar();
        println!("bar, {name} (visible: {visible}, tooltip: {tooltip})\n{tree}");

        let mut texts = vec!["1"];
        texts.extend(figures);
        assert_eq!(widget.bar_texts(), texts, "{name}");
    }

    let widget = Widget::showing(Shell::new(), &document);
    println!("panel\n{}", outline(&widget.shell.panel()));
    assert!(widget.shell.panel().shows(TITLE));
    assert!(widget.shell.panel().shows("example-one"));
    assert!(widget.shell.panel().shows("2 more not listed"));
}
