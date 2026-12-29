//! The session tag: a colour the user gives a session to tell it from others.
//!
//! The words are listed in `web/tests/fixtures/session-tags.json` too, which the page is held to.

use serde_json::Value;

use crate::board::{Board, Fields};

/// The member of the session that holds the tag.
const TAG: &str = "tag";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionTag {
    Sky,
    Teal,
    Lime,
    Pink,
    Purple,
}

impl SessionTag {
    /// Every tag, in the order they are offered in.
    pub const ALL: [Self; 5] = [Self::Sky, Self::Teal, Self::Lime, Self::Pink, Self::Purple];

    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tag| tag.word() == word)
    }

    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Sky => "sky",
            Self::Teal => "teal",
            Self::Lime => "lime",
            Self::Pink => "pink",
            Self::Purple => "purple",
        }
    }

    /// The entry of the 256-colour table that a terminal shows the tag in. Each can be told from
    /// both a black and a white background.
    #[must_use]
    pub const fn colour(self) -> u8 {
        match self {
            Self::Sky => 32,
            Self::Teal => 30,
            Self::Lime => 64,
            Self::Pink => 168,
            Self::Purple => 98,
        }
    }

    /// The tag among the fields of a session; a word that is not known counts as none.
    #[must_use]
    pub fn of(session: &Fields) -> Option<Self> {
        session
            .get(TAG)
            .and_then(Value::as_str)
            .and_then(Self::from_word)
    }
}

/// Gives the session the tag, or takes its tag away with `None`, and tells whether that changed
/// what is stored.
pub fn set(board: &mut Board, tag: Option<SessionTag>) -> bool {
    let mut session = board.session_mut();
    let word = tag.map(SessionTag::word);
    match word {
        Some(word) if session.get(TAG).and_then(Value::as_str) != Some(word) => {
            session.set(TAG, word);
            true
        }
        None if session.get(TAG).is_some() => {
            session.remove(TAG);
            true
        }
        _ => false,
    }
}

/// Takes the tag off the board as it is stored there. A word that is not known stays.
pub(crate) fn take(board: &mut Board) -> Option<SessionTag> {
    let tag = SessionTag::of(board.session().into_fields())?;
    set(board, None);
    Some(tag)
}

/// Gives the board the tag if it has none of its own, and tells whether it did.
pub(crate) fn give(board: &mut Board, tag: SessionTag) -> bool {
    SessionTag::of(board.session().into_fields()).is_none() && set(board, Some(tag))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The relative luminance of an entry of the colour cube, which takes the entries 16 to 231.
    fn luminance(entry: u8) -> f64 {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let place = usize::from(entry - 16);
        let [red, green, blue] = [place / 36, place / 6 % 6, place % 6].map(|level| {
            let part = f64::from(LEVELS[level]) / 255.0;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    #[test]
    fn each_tag_has_its_entry_and_shows_on_black_and_on_white() {
        assert_eq!(
            SessionTag::ALL.map(SessionTag::colour),
            [32, 30, 64, 168, 98]
        );
        for tag in SessionTag::ALL {
            let luminance = luminance(tag.colour());
            let on_black = (luminance + 0.05) / 0.05;
            let on_white = 1.05 / (luminance + 0.05);
            assert!(on_black >= 3.0, "{tag:?} on black: {on_black}");
            assert!(on_white >= 3.0, "{tag:?} on white: {on_white}");
        }
    }
}
