//! Which pull requests are taken for deploy, and what a deploy request is answered with. The
//! requests themselves are kept in the [`deploy_queue`](crate::deploy_queue).

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

use crate::board::{Board, Fields};
use crate::config::DEPLOY_OWNERS;
use crate::deployments::RowState;
use crate::events::PendingEvent;
use crate::pull_request::PullRequest;

/// The deploy states that end a request.
pub(crate) const DEPLOY_OVER: [&str; 3] = [
    RowState::Succeeded.as_str(),
    RowState::Failed.as_str(),
    RowState::Cancelled.as_str(),
];

/// A request the board turns down, with the HTTP status it is answered with.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("expected the URL of a GitHub pull request")]
    NotAPullRequest,
    #[error("deploy requests are not taken for repositories of {owner}")]
    ForeignOwner { owner: String },
    #[error(
        "deploy requests are taken for no repository until {} names their owners",
        DEPLOY_OWNERS
    )]
    NoOwners,
    /// The request is in the queue, and nothing is there to take it.
    #[error(
        "no deploy hub runs and the board cannot start one: {missing}; start one with /deploy-hub \
         in a launched session"
    )]
    NoHub { missing: String },
}

impl Refusal {
    #[must_use]
    pub const fn status(&self) -> u16 {
        match self {
            Self::NotAPullRequest => 400,
            Self::ForeignOwner { .. } | Self::NoOwners => 403,
            Self::NoHub { .. } => 503,
        }
    }
}

/// Where a pull request's deployment stands: the item as the API shows it, the session whose board
/// shows it, and whether a request finds a deploy hub now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeployStatus {
    pub item: Option<Fields>,
    pub session: Option<String>,
    #[serde(rename = "hubListening")]
    pub hub_listening: bool,
}

/// The pull request at `url`, if deploy requests are taken for its owner. `owners` are lowercased.
///
/// # Errors
///
/// Returns [`Refusal::NotAPullRequest`], [`Refusal::NoOwners`] or [`Refusal::ForeignOwner`].
pub fn taken_pull(url: Option<&str>, owners: &BTreeSet<String>) -> Result<PullRequest, Refusal> {
    let pull = url
        .and_then(PullRequest::from_url)
        .ok_or(Refusal::NotAPullRequest)?;
    if owners.is_empty() {
        Err(Refusal::NoOwners)
    } else if owners.contains(&pull.owner().to_ascii_lowercase()) {
        Ok(pull)
    } else {
        Err(Refusal::ForeignOwner {
            owner: pull.owner().to_owned(),
        })
    }
}

/// The event of a request that was turned down. `url` is the request's as it came.
#[must_use]
pub fn refused_event(url: Option<&Value>, status: u16, error: &str) -> PendingEvent {
    PendingEvent::new(
        "deploy_requested",
        [
            ("url", url.cloned().unwrap_or(Value::Null)),
            ("outcome", "refused".into()),
            ("status", status.into()),
            ("error", error.into()),
        ],
    )
}

/// The deploy hub of boards that a queue is made from: of the sessions that declared themselves
/// one and that a message can be typed into, the one whose board was written to last.
/// `is_reachable` tells the latter by a session's id and board.
#[must_use]
pub fn hub_of(
    boards: &[(String, Board)],
    is_reachable: impl Fn(&str, &Board) -> bool,
) -> Option<&str> {
    boards
        .iter()
        .filter(|(sid, board)| {
            let session = board.session();
            session.accepts_deploy_requests() && !session.is_archived() && is_reachable(sid, board)
        })
        .max_by_key(|(sid, board)| (board.seq(), sid.as_str()))
        .map(|(sid, _)| sid.as_str())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn taken(url: &str) -> Result<PullRequest, Refusal> {
        taken_pull(Some(url), &BTreeSet::from(["example-org".to_owned()]))
    }

    #[test]
    fn a_pull_request_url_gives_the_normal_url() {
        for url in [
            "https://github.com/Example-Org/shop.api/pull/42",
            "https://github.com/Example-Org/shop.api/pull/42/files",
            "https://github.com/Example-Org/shop.api/pull/42?x",
            "https://github.com/Example-Org/shop.api/pull/42#y",
            "https://github.com/Example-Org/shop.api/pull/42/",
        ] {
            let pull = taken(url).expect("a pull request");
            assert_eq!((pull.repository(), pull.number()), ("shop.api", 42));
            assert_eq!(
                pull.url(),
                "https://github.com/Example-Org/shop.api/pull/42"
            );
        }
    }

    #[test]
    fn anything_else_is_not_a_pull_request() {
        assert_eq!(
            taken_pull(None, &BTreeSet::new()),
            Err(Refusal::NotAPullRequest)
        );
        for url in [
            "https://github.com/example-org/shop/pull/0",
            "https://github.com/example-org/shop/pull/042",
            "https://github.com/example-org/shop/pull/4x",
            "https://github.com/example-org/shop/pull/42x",
            "https://github.com/example-org/shop/pull/-1",
            "https://github.com/example-org/shop/pull/",
            "https://github.com/example-org/shop/pulls/42",
            "https://github.com/example-org/shop/issues/42",
            "https://github.com/example-org/pull/42",
            "https://github.com/example-org/shop/pull/99999999999999999999999",
            "https://github.com/example-org/shop/pull/42\n",
            "https://github.com/example-org/shop/pull/42/a\nb",
            " https://github.com/example-org/shop/pull/42",
            "http://github.com/example-org/shop/pull/42",
            "https://www.github.com/example-org/shop/pull/42",
            "https://gitlab.com/example-org/shop/pull/42",
            "https://github.com.evil.example/example-org/shop/pull/42",
            "https://github.com/ex_ample/shop/pull/42",
            "",
        ] {
            assert_eq!(taken(url), Err(Refusal::NotAPullRequest), "{url:?}");
        }
    }

    #[test]
    fn an_owner_that_is_not_configured_is_refused_with_its_own_spelling() {
        let refusal = taken("https://github.com/Acme/shop/pull/1").expect_err("refused");

        assert_eq!(refusal.status(), 403);
        assert_eq!(
            refusal.to_string(),
            "deploy requests are not taken for repositories of Acme"
        );
    }

    #[test]
    fn with_no_owner_configured_the_refusal_names_the_setting() {
        let url = "https://github.com/example-org/shop/pull/1";
        let refusal = taken_pull(Some(url), &BTreeSet::new()).expect_err("refused");

        assert_eq!(refusal.status(), 403);
        assert_eq!(
            refusal.to_string(),
            "deploy requests are taken for no repository until AGENT_BOARD_DEPLOY_OWNERS names \
             their owners"
        );
    }

    #[test]
    fn the_refusals_carry_their_status_and_message() {
        assert_eq!(
            (
                Refusal::NotAPullRequest.status(),
                Refusal::NotAPullRequest.to_string()
            ),
            (400, "expected the URL of a GitHub pull request".to_owned())
        );
        let no_hub = Refusal::NoHub {
            missing: "a setting is not set".to_owned(),
        };
        assert_eq!(
            (no_hub.status(), no_hub.to_string()),
            (
                503,
                "no deploy hub runs and the board cannot start one: a setting is not set; start \
                 one with /deploy-hub in a launched session"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_refusal_is_recorded_with_the_url_as_it_came() {
        for (url, recorded) in [
            (Some(json!(42)), json!(42)),
            (Some(json!("nope")), json!("nope")),
            (None, Value::Null),
        ] {
            let event = refused_event(url.as_ref(), 400, "no");
            assert_eq!(event.name(), "deploy_requested");
            assert_eq!(
                event.fields(),
                [
                    ("url", recorded),
                    ("outcome", "refused".into()),
                    ("status", 400.into()),
                    ("error", "no".into()),
                ]
            );
        }
    }

    fn board(seq: i64, session: &Value) -> Board {
        Board::from_value(json!({"version": 1, "seq": seq, "session": session, "items": {}}))
            .expect("a board")
    }

    #[test]
    fn the_hub_is_the_reachable_session_written_to_last() {
        let hub = json!({"views": ["deployments"]});
        let boards = [
            ("unreachable", 99, &hub),
            (
                "archived",
                98,
                &json!({"views": ["deployments"], "archived": true}),
            ),
            ("plain", 97, &json!({})),
            ("a", 20, &hub),
            ("b", 20, &hub),
            ("old", 10, &hub),
        ]
        .map(|(sid, seq, session)| (sid.to_owned(), board(seq, session)));

        assert_eq!(hub_of(&boards, |sid, _| sid != "unreachable"), Some("b"));
        assert_eq!(hub_of(&boards, |sid, _| sid == "old"), Some("old"));
        assert_eq!(hub_of(&boards, |_, _| false), None);
    }
}
