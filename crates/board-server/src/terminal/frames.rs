//! The text frames of the terminal WebSocket, as JSON objects with a `type`.

use serde::{Deserialize, Serialize};

/// The most columns or rows a page may ask the session size to be.
const MAX_FIT_DIMENSION: u16 = 1000;

/// A text frame the server sends to the page. Terminal bytes travel in binary frames instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(super) enum ServerFrame {
    /// The page resets its emulator; a snapshot follows.
    Reset,
    /// The session size, sent before every snapshot and on every change.
    Size { cols: u16, rows: u16 },
    /// Whether this browser viewer is the responder.
    Responder { responder: bool },
    /// The session ended; the exit code is left out when it is unknown.
    Ended {
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<u8>,
    },
    /// Sent regularly so the page can tell a dead connection from a quiet session.
    Alive,
    /// Who has the terminal's size and what the page's request about it came to.
    SizeFact(SizeFact),
}

/// What is so about the terminal's size, told at each change, with each answer and at the end of
/// each catch-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
pub(super) struct SizeFact {
    /// Higher with each change of the owner or the size, for all pages of the session alike.
    pub generation: u64,
    pub owner: SizeOwner,
    pub cols: u16,
    pub rows: u16,
    /// The `seq` of the latest request of this page connection that is answered, 0 before the
    /// first.
    pub answered: u64,
    /// What the latest request came to. Says nothing while `answered` is 0.
    pub outcome: SizeOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[serde(rename_all = "camelCase")]
pub(super) enum SizeOwner {
    /// The page that is told.
    You,
    /// Another page.
    Page,
    /// A desktop terminal, or nobody.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[serde(rename_all = "camelCase")]
pub(super) enum SizeOutcome {
    /// It is as the page wants it.
    Applied,
    /// It is not: something else came first, or the page does not own the size it only kept.
    Refused,
    /// Nothing is known yet; another fact follows when it is.
    NotYet,
}

impl ServerFrame {
    pub(super) fn text(self) -> String {
        match serde_json::to_string(&self) {
            Ok(text) => text,
            // The frames hold numbers, booleans and names only, which always serialise.
            Err(error) => unreachable!("a server frame did not serialise: {error}"),
        }
    }
}

/// A text frame the page sends to the server. Input bytes travel in binary frames instead.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum PageFrame {
    /// The message box's text, to be delivered as one piece.
    Message { text: String },
    /// The size the page's terminal fits, which the page asks to become the session size.
    Fit { cols: u16, rows: u16 },
    /// The page gives the size up, when its browser viewer is the size owner.
    Release,
    /// What the page wants the size to be. Each is answered with a `sizeFact`.
    WantSize {
        want: Want,
        /// The number of the request among those of this page connection, from 1.
        seq: u64,
        /// The size the page's terminal fits.
        cols: u16,
        rows: u16,
    },
    /// The page starts to write into the prompt in several steps, or is still at it.
    HoldPrompt,
    /// The page is done with that.
    ReleasePrompt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Want {
    /// Own the size, at the size the page's terminal fits.
    Take,
    /// That size for the terminal, if the page owns it.
    Keep,
    /// Not own the size.
    Release,
}

impl PageFrame {
    /// The frame `text` holds, or `None` when it is not valid JSON, not an object of a known
    /// type with the fields that type needs, or asks for a size outside `1..=1000`. Fields it
    /// does not know are ignored.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let frame: Self = serde_json::from_str(text).ok()?;
        match frame {
            Self::Fit { cols, rows } | Self::WantSize { cols, rows, .. }
                if !(1..=MAX_FIT_DIMENSION).contains(&cols)
                    || !(1..=MAX_FIT_DIMENSION).contains(&rows) =>
            {
                None
            }
            frame => Some(frame),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_frame_is_a_typed_object() {
        assert_eq!(ServerFrame::Reset.text(), r#"{"type":"reset"}"#);
    }

    #[test]
    fn a_size_frame_carries_columns_and_rows() {
        assert_eq!(
            ServerFrame::Size {
                cols: 120,
                rows: 40
            }
            .text(),
            r#"{"type":"size","cols":120,"rows":40}"#
        );
    }

    #[test]
    fn a_responder_frame_carries_the_flag() {
        assert_eq!(
            ServerFrame::Responder { responder: true }.text(),
            r#"{"type":"responder","responder":true}"#
        );
        assert_eq!(
            ServerFrame::Responder { responder: false }.text(),
            r#"{"type":"responder","responder":false}"#
        );
    }

    #[test]
    fn an_ended_frame_carries_the_exit_code_when_it_is_known() {
        assert_eq!(
            ServerFrame::Ended { exit_code: Some(3) }.text(),
            r#"{"type":"ended","exitCode":3}"#
        );
        assert_eq!(
            ServerFrame::Ended { exit_code: Some(0) }.text(),
            r#"{"type":"ended","exitCode":0}"#
        );
    }

    #[test]
    fn an_ended_frame_leaves_out_an_unknown_exit_code() {
        assert_eq!(
            ServerFrame::Ended { exit_code: None }.text(),
            r#"{"type":"ended"}"#
        );
    }

    #[test]
    fn an_alive_frame_is_a_typed_object() {
        assert_eq!(ServerFrame::Alive.text(), r#"{"type":"alive"}"#);
    }

    #[test]
    fn a_size_fact_names_the_owner_the_size_and_the_answer() {
        let fact = SizeFact {
            generation: 7,
            owner: SizeOwner::Page,
            cols: 120,
            rows: 40,
            answered: 3,
            outcome: SizeOutcome::NotYet,
        };
        assert_eq!(
            ServerFrame::SizeFact(fact).text(),
            r#"{"type":"sizeFact","generation":7,"owner":"page","cols":120,"rows":40,"answered":3,"outcome":"notYet"}"#
        );
    }

    #[test]
    fn a_wish_about_the_size_is_parsed() {
        for (text, want) in [
            ("take", Want::Take),
            ("keep", Want::Keep),
            ("release", Want::Release),
        ] {
            let frame =
                format!(r#"{{"type":"wantSize","want":"{text}","seq":1,"cols":1000,"rows":1}}"#);
            assert_eq!(
                PageFrame::parse(&frame),
                Some(PageFrame::WantSize {
                    want,
                    seq: 1,
                    cols: 1000,
                    rows: 1
                })
            );
        }
    }

    #[test]
    fn a_wish_about_the_size_without_a_size_within_the_bounds_is_ignored() {
        for rest in [
            r#""want":"release","seq":1,"cols":0,"rows":40"#,
            r#""want":"take","seq":1,"cols":120,"rows":1001"#,
            r#""want":"release","seq":1"#,
            r#""want":"grab","seq":1,"cols":120,"rows":40"#,
        ] {
            let frame = format!(r#"{{"type":"wantSize",{rest}}}"#);
            assert_eq!(PageFrame::parse(&frame), None, "{frame}");
        }
    }

    #[test]
    fn a_message_is_parsed() {
        assert_eq!(
            PageFrame::parse(r#"{"type":"message","text":"run the tests"}"#),
            Some(PageFrame::Message {
                text: "run the tests".into()
            })
        );
    }

    #[test]
    fn a_multi_line_message_with_a_trailing_newline_arrives_unchanged() {
        let frame = PageFrame::parse(r#"{"type":"message","text":"  first\n\tsecond  \n\n"}"#);

        assert_eq!(
            frame,
            Some(PageFrame::Message {
                text: "  first\n\tsecond  \n\n".into()
            })
        );
    }

    #[test]
    fn an_empty_message_is_parsed() {
        assert_eq!(
            PageFrame::parse(r#"{"type":"message","text":""}"#),
            Some(PageFrame::Message {
                text: String::new()
            })
        );
    }

    #[test]
    fn a_message_without_text_or_with_other_text_types_is_ignored() {
        assert_eq!(PageFrame::parse(r#"{"type":"message"}"#), None);
        assert_eq!(PageFrame::parse(r#"{"type":"message","text":null}"#), None);
        assert_eq!(PageFrame::parse(r#"{"type":"message","text":5}"#), None);
        assert_eq!(PageFrame::parse(r#"{"type":"message","text":["a"]}"#), None);
    }

    #[test]
    fn a_fit_is_parsed() {
        assert_eq!(
            PageFrame::parse(r#"{"type":"fit","cols":120,"rows":40}"#),
            Some(PageFrame::Fit {
                cols: 120,
                rows: 40
            })
        );
    }

    #[test]
    fn a_fit_at_the_bounds_is_parsed() {
        assert_eq!(
            PageFrame::parse(r#"{"type":"fit","cols":1,"rows":1}"#),
            Some(PageFrame::Fit { cols: 1, rows: 1 })
        );
        assert_eq!(
            PageFrame::parse(r#"{"type":"fit","cols":1000,"rows":1000}"#),
            Some(PageFrame::Fit {
                cols: 1000,
                rows: 1000
            })
        );
    }

    #[test]
    fn a_fit_outside_the_bounds_is_ignored() {
        for text in [
            r#"{"type":"fit","cols":0,"rows":24}"#,
            r#"{"type":"fit","cols":80,"rows":0}"#,
            r#"{"type":"fit","cols":1001,"rows":24}"#,
            r#"{"type":"fit","cols":80,"rows":1001}"#,
            r#"{"type":"fit","cols":-1,"rows":24}"#,
            r#"{"type":"fit","cols":70000,"rows":24}"#,
        ] {
            assert_eq!(PageFrame::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_fit_with_a_missing_or_mistyped_size_is_ignored() {
        for text in [
            r#"{"type":"fit"}"#,
            r#"{"type":"fit","cols":80}"#,
            r#"{"type":"fit","rows":24}"#,
            r#"{"type":"fit","cols":"80","rows":24}"#,
            r#"{"type":"fit","cols":80.5,"rows":24}"#,
            r#"{"type":"fit","cols":null,"rows":24}"#,
        ] {
            assert_eq!(PageFrame::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_release_is_parsed() {
        assert_eq!(
            PageFrame::parse(r#"{"type":"release"}"#),
            Some(PageFrame::Release)
        );
    }

    #[test]
    fn holding_and_releasing_the_prompt_are_parsed() {
        assert_eq!(
            PageFrame::parse(r#"{"type":"holdPrompt"}"#),
            Some(PageFrame::HoldPrompt)
        );
        assert_eq!(
            PageFrame::parse(r#"{"type":"releasePrompt"}"#),
            Some(PageFrame::ReleasePrompt)
        );
    }

    #[test]
    fn unknown_fields_are_ignored() {
        assert_eq!(
            PageFrame::parse(r#"{"type":"fit","cols":80,"rows":24,"extra":true}"#),
            Some(PageFrame::Fit { cols: 80, rows: 24 })
        );
        assert_eq!(
            PageFrame::parse(r#"{"extra":1,"type":"message","text":"a"}"#),
            Some(PageFrame::Message { text: "a".into() })
        );
        assert_eq!(
            PageFrame::parse(r#"{"type":"release","cols":80}"#),
            Some(PageFrame::Release)
        );
    }

    #[test]
    fn unknown_or_missing_types_are_ignored() {
        for text in [
            r#"{"type":"resize","cols":80,"rows":24}"#,
            r#"{"type":"reset"}"#,
            r#"{"type":5}"#,
            r#"{"type":null}"#,
            r#"{"cols":80,"rows":24}"#,
            "{}",
        ] {
            assert_eq!(PageFrame::parse(text), None, "{text}");
        }
    }

    #[test]
    fn anything_that_is_not_a_json_object_is_ignored() {
        for text in [
            "",
            "not json",
            "{",
            r#"{"type":"message","text":"a""#,
            "null",
            "true",
            "7",
            r#""message""#,
            r#"[{"type":"message","text":"a"}]"#,
        ] {
            assert_eq!(PageFrame::parse(text), None, "{text}");
        }
    }
}
