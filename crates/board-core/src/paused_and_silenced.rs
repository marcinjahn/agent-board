//! What a pause and a silence change of how a session is listed, counted and told of.
//!
//! The cases in `web/tests/fixtures/paused-and-silenced.json` are the table this rule is held to,
//! and the page's rule is held to the same one. A session is taken as the JSON the board's answer
//! has for it. The group and the count it would have without a pause are the reader's own to work
//! out, and are given to the rule.

use std::borrow::Cow;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::{Board, Fields};
use crate::delivery::Applied;
use crate::deployment_wait;
use crate::events::PendingEvent;
use crate::json::is_truthy;
use crate::pause::{self, PauseFacts};
use crate::session_tag::{self, SessionTag};
use crate::time;

/// The key of the group of the paused sessions.
pub const GROUP: &str = "paused";
/// The title of that group.
pub const GROUP_TITLE: &str = "Paused";
/// The keys of the groups it stands between: "Running" before it and "Ended" after it.
pub const GROUP_PLACE: (&str, &str) = ("running", "ended");

/// The ordinary group of the sessions that wait for the user.
const WAITING_GROUP: &str = "waiting";

/// The member of the session that holds the silence.
const SILENCED: &str = "silenced";

/// The members of the board's answer that tell of a session's resumed start.
pub const RESUMING: &str = "resuming";
pub const RESUME_FAILED: &str = "resumeFailed";

/// The silence of a session: nothing it does notifies, and no total counts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Silenced {
    #[serde(with = "time::millis")]
    pub since: Timestamp,
}

impl Silenced {
    /// The silence among the fields of a session; one that cannot be read counts as none.
    #[must_use]
    pub fn of(session: &Fields) -> Option<Self> {
        Self::deserialize(session.get(SILENCED)?).ok()
    }
}

/// Silences the session, or ends its silence. A silenced session keeps the time it was silenced at
/// first.
pub fn set_silenced(board: &mut Board, sid: &str, silenced: bool, at: Timestamp) -> Applied {
    let mut session = board.session_mut();
    let name = if silenced {
        if Silenced::of(session.fields()).is_some() {
            return Applied::unchanged(());
        }
        let mut silence = Fields::new();
        silence.insert("since".to_owned(), time::format_millis(at).into());
        session.set(SILENCED, silence);
        "silenced"
    } else {
        if session.get(SILENCED).is_none() {
            return Applied::unchanged(());
        }
        session.remove(SILENCED);
        "silence_ended"
    };
    Applied::changed(PendingEvent::new(name, [("session", sid.into())]))
}

/// The pause, the silence, the session tag and the deployment waits of a session, taken off its
/// board. A session that goes on under a new id keeps each, and each is on one board only.
#[derive(Debug)]
pub struct Moved {
    pause: Option<Value>,
    silence: Option<Value>,
    tag: Option<SessionTag>,
    waits: deployment_wait::Taken,
}

impl Moved {
    /// Takes each off the board of the id the session had.
    #[must_use]
    pub fn off(board: &mut Board) -> Self {
        let pause = pause::take(board);
        let mut session = board.session_mut();
        let silence = Silenced::of(session.fields())
            .and_then(|_| session.get(SILENCED))
            .cloned();
        if silence.is_some() {
            session.remove(SILENCED);
        }
        let tag = session_tag::take(board);
        let waits = deployment_wait::take(board);
        Self {
            pause,
            silence,
            tag,
            waits,
        }
    }

    /// Gives the board each that it has none of itself, the waits being told apart by address and
    /// point, and tells whether that was anything.
    pub fn give_to(self, board: &mut Board) -> bool {
        let pause_given = self.pause.is_some_and(|stored| pause::give(board, stored));
        let mut session = board.session_mut();
        let silence = self
            .silence
            .filter(|_| Silenced::of(session.fields()).is_none());
        let silence_given = silence.is_some();
        if let Some(silence) = silence {
            session.set(SILENCED, silence);
        }
        let tag_given = self.tag.is_some_and(|tag| session_tag::give(board, tag));
        let waits_given = deployment_wait::give(board, self.waits);
        pause_given || silence_given || tag_given || waits_given
    }
}

/// How the resumed start of a session stands while the session is not live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumedStart {
    UnderWay,
    Failed { reason: String },
}

impl ResumedStart {
    /// The resumed start among the fields of a session. The board's answer gives the reason of a
    /// failed one as a member of an object; the reason alone is read as well.
    #[must_use]
    pub fn of(session: &Fields) -> Option<Self> {
        if session.get(RESUMING).is_some_and(is_truthy) {
            return Some(Self::UnderWay);
        }
        let failed = session.get(RESUME_FAILED)?;
        let reason = failed.get("reason").unwrap_or(failed).as_str()?.to_owned();
        Some(Self::Failed { reason })
    }

    /// The words of the resumed start.
    #[must_use]
    pub fn words(&self) -> Cow<'static, str> {
        match self {
            Self::UnderWay => "Resuming…".into(),
            Self::Failed { reason } => format!("Could not be resumed: {reason}").into(),
        }
    }
}

/// The words the board draws for a paused session. Those of its resumed start win over those of the
/// pause itself.
fn words_of_paused(pause: &PauseFacts, resumed_start: Option<&ResumedStart>) -> Cow<'static, str> {
    resumed_start.map_or_else(|| pause.words().into(), ResumedStart::words)
}

/// The `pause` member of a session in the board's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShownPause {
    #[serde(flatten)]
    pub facts: PauseFacts,
    words: Cow<'static, str>,
}

impl ShownPause {
    #[must_use]
    pub fn new(facts: PauseFacts, resumed_start: Option<&ResumedStart>) -> Self {
        Self {
            words: words_of_paused(&facts, resumed_start),
            facts,
        }
    }
}

/// What a session of the board's answer says of its pause, its silence and its resumed start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PausedAndSilenced {
    /// The pause; one that cannot be read counts as none.
    pub pause: Option<PauseFacts>,
    pub is_silenced: bool,
    pub resumed_start: Option<ResumedStart>,
}

impl PausedAndSilenced {
    #[must_use]
    pub fn of(session: &Fields) -> Self {
        let is_live = session.get("live").is_some_and(is_truthy);
        Self {
            pause: session
                .get("pause")
                .and_then(|pause| PauseFacts::deserialize(pause).ok())
                .map(|pause| PauseFacts {
                    not_running: pause.not_running || !is_live,
                    ..pause
                }),
            is_silenced: Silenced::of(session).is_some(),
            resumed_start: ResumedStart::of(session),
        }
    }

    /// The group that takes the place of the `ordinary` one, if any does. A paused session that
    /// waits for the user stays where the user looks for it.
    #[must_use]
    pub fn group(&self, ordinary: &str) -> Option<&'static str> {
        let pause = self.pause.as_ref()?;
        (pause.not_running || ordinary != WAITING_GROUP).then_some(GROUP)
    }

    /// The words the board draws for the session.
    #[must_use]
    pub fn words(&self) -> Option<Cow<'static, str>> {
        let resumed_start = self.resumed_start.as_ref();
        self.pause.as_ref().map_or_else(
            || resumed_start.map(ResumedStart::words),
            |pause| Some(words_of_paused(pause, resumed_start)),
        )
    }

    /// The count to show in place of the `ordinary` one.
    #[must_use]
    pub fn count(&self, ordinary: u64) -> u64 {
        if self.pause.as_ref().is_some_and(|pause| pause.not_running) {
            0
        } else {
            ordinary
        }
    }

    /// Whether the session's count is part of a total.
    #[must_use]
    pub const fn is_in_total(&self) -> bool {
        !self.is_silenced
    }

    /// Whether the user is to be told that the paused session works again.
    #[must_use]
    pub fn is_notice_due(&self) -> bool {
        !self.is_silenced
            && self.pause.as_ref().is_some_and(|pause| {
                !pause.not_running
                    && pause
                        .working_again
                        .as_ref()
                        .is_some_and(|working| working.notice_due)
            })
    }

    /// How many background tasks still run, when the answer says so.
    #[must_use]
    pub fn background_running(&self) -> Option<u64> {
        self.pause.as_ref()?.background_running
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn at(text: &str) -> Timestamp {
        time::parse(text).expect("a time")
    }

    #[test]
    fn a_silence_keeps_its_first_time_and_leaves_the_pause_alone() {
        let pause = json!({"any": "thing"});
        let mut board =
            Board::from_value(json!({"session": {"pause": pause}, "items": {}})).expect("a board");

        let first = set_silenced(&mut board, "s", true, at("2026-12-29T10:00:00.000Z"));
        assert!(first.changed);
        let again = set_silenced(&mut board, "s", true, at("2026-12-29T11:00:00.000Z"));
        assert!(!again.changed);
        assert_eq!(
            board.session().get("silenced"),
            Some(&json!({"since": "2026-12-29T10:00:00.000Z"}))
        );

        assert!(set_silenced(&mut board, "s", false, at("2026-12-29T12:00:00.000Z")).changed);
        assert!(!set_silenced(&mut board, "s", false, at("2026-12-29T12:00:00.000Z")).changed);
        assert_eq!(board.session().get("silenced"), None);
        assert_eq!(board.session().get("pause"), Some(&pause));
    }

    #[test]
    fn members_that_cannot_be_read_count_as_none() {
        for (pause, silenced) in [
            (json!(null), json!(null)),
            (json!("paused"), json!(true)),
            (json!({}), json!({})),
            (json!({"state": "asleep"}), json!({"since": "today"})),
        ] {
            let session = json!({"live": true, "pause": pause, "silenced": silenced});
            let read = PausedAndSilenced::of(session.as_object().expect("an object"));
            assert_eq!(read.pause, None, "{session}");
            assert!(!read.is_silenced, "{session}");
        }
    }
}
