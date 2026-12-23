//! The custom views: named blocks of a session's Decisions view that only some sessions have, each
//! with its own rows. A view is registered in [`VIEWS`], whose order is the order they are shown in.
//!
//! A session declares a view by a field of its own. The initiative directory it names declares
//! `initiative`; every written view is declared by its name in the session's `views`, and
//! `deployments` also by `acceptsDeployRequests`.

use std::borrow::Borrow;

use crate::board::{Fields, Item, Session};

/// Where the rows of a custom view come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    /// The session names a source once, and the server reads it.
    Read,
    /// The session, and the agents it hands a row to, write the rows, which are items.
    Written,
}

/// The registration of a custom view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomView {
    pub name: &'static str,
    pub kind: ViewKind,
    /// What the header of a session that declared the view says of it.
    pub label: Option<&'static str>,
    /// The kind of the items that are its rows; a read view has none.
    pub item_kind: Option<&'static str>,
}

pub const INITIATIVE: CustomView = CustomView {
    name: "initiative",
    kind: ViewKind::Read,
    label: None,
    item_kind: None,
};

pub const DEPLOYMENTS: CustomView = CustomView {
    name: "deployments",
    kind: ViewKind::Written,
    label: Some("Deploy hub"),
    item_kind: Some("deploy"),
};

/// Every custom view, in the order they are shown in.
pub const VIEWS: [CustomView; 2] = [INITIATIVE, DEPLOYMENTS];

/// The names of the views the session declared, in the order they are shown in.
#[must_use]
pub fn declared<F: Borrow<Fields>>(session: &Session<F>) -> Vec<&'static str> {
    names(|view| is_declared(session, view))
}

/// The names of the views to draw for the session, in the order they are shown in: a read view
/// when there is a summary of its source, a written one when it is declared or has a row that is
/// not dropped. `has_summary` says whether there is one of the session's initiative.
#[must_use]
pub fn to_draw<'a, F: Borrow<Fields>>(
    session: &Session<F>,
    items: impl IntoIterator<Item = Item<&'a Fields>>,
    has_summary: bool,
) -> Vec<&'static str> {
    let row_kinds: Vec<&str> = items
        .into_iter()
        .filter(|item| item.status() != Some("dropped"))
        .filter_map(|item| item.into_fields().get("kind")?.as_str())
        .collect();
    names(|view| match view.kind {
        ViewKind::Read => has_summary,
        ViewKind::Written => {
            is_declared(session, view)
                || view.item_kind.is_some_and(|kind| row_kinds.contains(&kind))
        }
    })
}

fn is_declared<F: Borrow<Fields>>(session: &Session<F>, view: &CustomView) -> bool {
    match view.kind {
        ViewKind::Read => session.names_initiative(),
        ViewKind::Written => {
            session.lists_view(view.name)
                || (view.name == DEPLOYMENTS.name && session.accepts_deploy_requests())
        }
    }
}

fn names(is_wanted: impl Fn(&CustomView) -> bool) -> Vec<&'static str> {
    VIEWS
        .iter()
        .filter(|view| is_wanted(view))
        .map(|view| view.name)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::board::Board;

    const NONE: [&str; 0] = [];

    #[test]
    fn every_registered_view_has_a_chapter_in_the_document() {
        let document = include_str!("../../../docs/custom-views.md");
        for view in VIEWS {
            let heading = format!("\n## The `{}` view\n", view.name);
            assert!(document.contains(&heading), "{} has no chapter", view.name);
        }
    }

    fn board(session: &Value, items: &Value) -> Board {
        Board::from_value(json!({"session": session, "items": items})).expect("a session board")
    }

    fn declared_by(session: &Value) -> Vec<&'static str> {
        declared(&board(session, &json!({})).session())
    }

    fn drawn(session: &Value, items: &Value, has_summary: bool) -> Vec<&'static str> {
        let board = board(session, items);
        to_draw(
            &board.session(),
            board.items().map(|(_, item)| item),
            has_summary,
        )
    }

    #[test]
    fn a_session_declares_a_view_by_its_list_or_by_the_field_that_stands_for_it() {
        for (session, expected) in [
            (json!({}), vec![]),
            (json!({"views": ["deployments"]}), vec!["deployments"]),
            (json!({"acceptsDeployRequests": true}), vec!["deployments"]),
            (json!({"initiativeDir": "/work/plan"}), vec!["initiative"]),
            (
                json!({"views": ["deployments"], "initiativeDir": "/work/plan"}),
                vec!["initiative", "deployments"],
            ),
            (
                json!({"views": [], "acceptsDeployRequests": false, "initiativeDir": null}),
                vec![],
            ),
            (json!({"views": ["unknown", 1]}), vec![]),
            (json!({"views": "deployments"}), vec![]),
        ] {
            assert_eq!(declared_by(&session), expected, "{session}");
        }
    }

    #[test]
    fn accepting_deploy_requests_declares_no_other_view() {
        let other = CustomView {
            name: "reviews",
            item_kind: Some("review"),
            ..DEPLOYMENTS
        };
        let board = board(&json!({"acceptsDeployRequests": true}), &json!({}));

        assert!(!is_declared(&board.session(), &other));
    }

    #[test]
    fn the_initiative_is_drawn_when_there_is_a_summary_of_it() {
        let named = json!({"initiativeDir": "/work/plan"});
        assert_eq!(drawn(&named, &json!({}), true), ["initiative"]);
        assert_eq!(drawn(&named, &json!({}), false), NONE);
    }

    #[test]
    fn deployments_are_drawn_when_declared_or_with_a_row_that_is_not_dropped() {
        let row = |status: &str| json!({"d": {"kind": "deploy", "status": status}});
        let hub = json!({"views": ["deployments"]});

        assert_eq!(drawn(&hub, &json!({}), false), ["deployments"]);
        assert_eq!(drawn(&json!({}), &row("open"), false), ["deployments"]);
        assert_eq!(drawn(&json!({}), &row("done"), false), ["deployments"]);
        assert_eq!(drawn(&json!({}), &row("dropped"), false), NONE);
        assert_eq!(
            drawn(&json!({}), &json!({"n": {"kind": "note"}}), false),
            NONE
        );
        assert_eq!(
            drawn(&hub, &row("open"), true),
            ["initiative", "deployments"]
        );
    }
}
