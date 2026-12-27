//! Automatic PR items: the `pr` items the server makes for the pull requests that session events
//! tell of, until the session lists such a pull request itself. The rules only, without I/O.

use crate::board::{Board, Fields, Item};
use crate::pull_request::PullRequest;

/// Lists a pull request, unless the board has a `pr` item of it, open or closed. Returns the id
/// of the item made at `at`, which has yet to be stamped as every written item is.
pub fn list(board: &mut Board, pull_request: &PullRequest, at: &str) -> Option<String> {
    let listed = board
        .items()
        .any(|(_, item)| item.pull_request().as_ref() == Some(pull_request));
    if listed {
        return None;
    }
    let item_id = free_id(board, pull_request);
    let mut item = Item::new(Fields::new());
    item.set("kind", "pr");
    item.set_status("open");
    item.set("url", pull_request.url());
    item.set("repo", pull_request.full_name());
    item.set("number", pull_request.number());
    item.set("automatic", true);
    board.add_item(&item_id, item, at);
    Some(item_id)
}

/// Removes every other automatic PR item of the pull request that the item of `item_id` is of:
/// what a session wrote itself takes the place of what the server made. Says whether any was
/// removed.
pub fn give_way(board: &mut Board, item_id: &str) -> bool {
    let Some(pull_request) = board.item(item_id).and_then(|item| item.pull_request()) else {
        return false;
    };
    let superseded: Vec<String> = board
        .items()
        .filter(|(id, item)| {
            *id != item_id
                && item.is_automatic()
                && item.pull_request().as_ref() == Some(&pull_request)
        })
        .map(|(id, _)| id.to_owned())
        .collect();
    for id in &superseded {
        board.remove_item(id);
    }
    !superseded.is_empty()
}

/// An id for the automatic item of a pull request that no item of the board has.
fn free_id(board: &Board, pull_request: &PullRequest) -> String {
    let base = format!(
        "pr-{}-{}-{}",
        pull_request.owner(),
        pull_request.repository(),
        pull_request.number()
    );
    let mut item_id = base.clone();
    let mut suffix = 2_u32;
    while board.item(&item_id).is_some() {
        item_id = format!("{base}-{suffix}");
        suffix += 1;
    }
    item_id
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const URL: &str = "https://github.com/example-owner/example-repo/pull/42";
    const AT: &str = "2026-12-15T10:00:00Z";
    const ID: &str = "pr-example-owner-example-repo-42";

    fn address() -> PullRequest {
        PullRequest::from_url(URL).expect("an address")
    }

    fn board(items: &Value) -> Board {
        Board::from_value(json!({"session": {}, "items": items})).expect("a board")
    }

    fn ids(board: &Board) -> Vec<&str> {
        board.items().map(|(id, _)| id).collect()
    }

    fn automatic() -> Value {
        json!({"kind": "pr", "status": "open", "url": URL, "automatic": true})
    }

    #[test]
    fn a_pull_request_the_board_does_not_hold_is_listed_as_an_open_item() {
        let mut board = board(&json!({}));

        assert_eq!(list(&mut board, &address(), AT).as_deref(), Some(ID));

        let item = board.item(ID).expect("the item");
        assert_eq!(
            Value::Object(item.fields().clone()),
            json!({
                "kind": "pr",
                "status": "open",
                "url": URL,
                "repo": "example-owner/example-repo",
                "number": 42,
                "automatic": true,
                "createdAt": AT,
            })
        );
    }

    #[test]
    fn a_pull_request_a_pr_item_is_of_is_not_listed_again() {
        for item in [
            automatic(),
            json!({"kind": "pr", "status": "done", "url": format!("{URL}/files")}),
            json!({"kind": "pr", "status": "dropped",
                "url": "https://github.com/Example-Owner/Example-Repo/pull/42"}),
            json!({"kind": "pr", "repo": "example-owner/example-repo", "number": 42}),
            json!({"kind": "pr", "url": "not an address",
                "repo": "Example-Owner/example-repo", "number": 42}),
        ] {
            let mut board = board(&json!({"own": item}));

            assert_eq!(list(&mut board, &address(), AT), None, "{item}");
            assert_eq!(ids(&board), ["own"], "{item}");
        }
    }

    #[test]
    fn an_item_that_is_not_of_the_pull_request_does_not_keep_it_off_the_board() {
        for item in [
            json!({"kind": "action", "url": URL}),
            json!({"kind": "pr", "url": "https://github.com/example-owner/example-repo/pull/43",
                "repo": "example-owner/example-repo", "number": 42}),
            json!({"kind": "pr", "repo": "example-owner/example-repo"}),
            json!({"kind": "pr", "repo": "example-owner/example-repo/pull/42/x", "number": 1}),
            json!({"kind": "pr", "repo": "example-repo", "number": 42}),
        ] {
            let mut board = board(&json!({"own": item}));

            assert_eq!(
                list(&mut board, &address(), AT).as_deref(),
                Some(ID),
                "{item}"
            );
        }
    }

    #[test]
    fn an_id_that_is_taken_gets_a_number() {
        let mut board = board(&json!({
            ID: {"kind": "note"},
            format!("{ID}-2"): {"kind": "note"},
        }));

        assert_eq!(list(&mut board, &address(), AT), Some(format!("{ID}-3")));
    }

    #[test]
    fn automatic_items_give_way_to_the_item_of_the_same_pull_request() {
        let mut board = board(&json!({
            "first": {"kind": "note"},
            ID: automatic(),
            "other": {"kind": "pr", "automatic": true,
                "url": "https://github.com/example-owner/example-repo/pull/43"},
            "own": {"kind": "pr", "url": URL},
            "last": {"kind": "note"},
        }));

        assert!(give_way(&mut board, "own"));
        assert_eq!(ids(&board), ["first", "other", "own", "last"]);
    }

    #[test]
    fn nothing_gives_way_without_another_item_of_the_pull_request() {
        let mut board = board(&json!({
            ID: automatic(),
            "own": {"kind": "pr", "url": URL},
            "note": {"kind": "note", "url": URL},
        }));

        for written in [ID, "note", "missing"] {
            assert!(!give_way(&mut board, written), "{written}");
        }
        assert_eq!(ids(&board), [ID, "own", "note"]);
    }
}
