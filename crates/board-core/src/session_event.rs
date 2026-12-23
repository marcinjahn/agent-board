//! A session event: one hook input of a session, reduced to what the board may learn from it, as
//! the `event` command posts it to the server, and the server's reply.
//!
//! The type only ever gains fields, and a receiver ignores those it does not know, so that a
//! sender and a server of different versions understand each other.

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::pull_request::PullRequest;
use crate::{delivery_mark, time};

/// The longest [`Line`], in characters.
pub const LINE_MAX_CHARS: usize = 200;

/// The hook events the board has names for, after Claude Code's `hook_event_name`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    SessionStart,
    SessionEnd,
    UserPromptSubmit,
    Stop,
    StopFailure,
    SubagentStop,
    Interrupt,
    Notification,
    PermissionRequest,
    PreToolUse,
    PostToolUse,
    PostToolUseFailure,
    TaskCreated,
    TaskCompleted,
}

impl HookEvent {
    const ALL: [Self; 14] = [
        Self::SessionStart,
        Self::SessionEnd,
        Self::UserPromptSubmit,
        Self::Stop,
        Self::StopFailure,
        Self::SubagentStop,
        Self::Interrupt,
        Self::Notification,
        Self::PermissionRequest,
        Self::PreToolUse,
        Self::PostToolUse,
        Self::PostToolUseFailure,
        Self::TaskCreated,
        Self::TaskCompleted,
    ];

    /// The event Claude Code calls `name`, or `None` for one the board has no name for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.as_str() == name)
    }

    /// Claude Code's name of the event.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SessionStart => "SessionStart",
            Self::SessionEnd => "SessionEnd",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::Stop => "Stop",
            Self::StopFailure => "StopFailure",
            Self::SubagentStop => "SubagentStop",
            Self::Interrupt => "Interrupt",
            Self::Notification => "Notification",
            Self::PermissionRequest => "PermissionRequest",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::PostToolUseFailure => "PostToolUseFailure",
            Self::TaskCreated => "TaskCreated",
            Self::TaskCompleted => "TaskCompleted",
        }
    }
}

/// Text that is safe to send and show: one line of at most [`LINE_MAX_CHARS`] characters, with
/// no control characters and never empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line(String);

impl Line {
    /// Makes a line of `text`: every run of whitespace, line breaks and control characters
    /// becomes one space, the ends are trimmed and the rest is cut at [`LINE_MAX_CHARS`]
    /// characters. `None` when nothing is left.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let words: Vec<&str> = text
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|word| !word.is_empty())
            .collect();
        let mut line: String = words.join(" ").chars().take(LINE_MAX_CHARS).collect();
        // The cut can fall right after a space.
        line.truncate(line.trim_end().len());
        (!line.is_empty()).then_some(Self(line))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One session event, the body of the request that posts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEvent {
    /// The session's name.
    pub name: String,
    /// Claude Code's `hook_event_name` as given; [`Self::kind`] says which event it is.
    pub event: String,
    /// When the hook's process started, to the millisecond on the wire.
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    /// The subagent the event belongs to; `None` for the main session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// The tool's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Whether a submitted prompt is the report of a background task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<bool>,
    /// Whether a background task still runs at the end of a turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_running: Option<bool>,
    /// How a session started, as given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What a tool call is for.
    #[serde(
        default,
        deserialize_with = "optional_line",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Line>,
    /// The subject of a created task.
    #[serde(
        default,
        deserialize_with = "optional_line",
        skip_serializing_if = "Option::is_none"
    )]
    pub subject: Option<Line>,
    /// The pull request a command of the call opened or found open.
    #[serde(
        default,
        deserialize_with = "optional_pull_request",
        skip_serializing_if = "Option::is_none"
    )]
    pub pull_request: Option<PullRequest>,
    /// The delivery marks in a submitted prompt.
    #[serde(
        default,
        deserialize_with = "delivery_mark::deserialize_marks",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub marks: Vec<String>,
}

impl SessionEvent {
    /// An event that carries nothing but what every event does.
    #[must_use]
    pub fn new(name: impl Into<String>, event: impl Into<String>, at: Timestamp) -> Self {
        Self {
            name: name.into(),
            event: event.into(),
            at,
            agent_id: None,
            tool: None,
            report: None,
            background_running: None,
            source: None,
            description: None,
            subject: None,
            pull_request: None,
            marks: Vec::new(),
        }
    }

    /// Which event this is, or `None` for one the board has no name for.
    #[must_use]
    pub fn kind(&self) -> Option<HookEvent> {
        HookEvent::from_name(&self.event)
    }
}

/// What the server did with a session event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventResult {
    /// The event is the session's, whether or not it changed anything.
    Taken,
    /// The session has no board, or its board has no link.
    NoLink,
    /// The session has moved to another id, or the event's name is not the one in the link;
    /// nothing was recorded.
    Dropped,
}

/// The server's reply to a session event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEventReply {
    pub result: EventResult,
}

fn optional_line<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Line>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    Ok(text.as_deref().and_then(Line::new))
}

/// Reads the address from `url` alone. A value of any other shape is no address, rather than a
/// reason to refuse the event.
fn optional_pull_request<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PullRequest>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value
        .get("url")
        .and_then(Value::as_str)
        .and_then(PullRequest::from_url))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const MINIMAL: &str = r#"{"name":"work","event":"Stop","at":"2025-12-15T07:05:45.123Z"}"#;

    const FULL: &str = concat!(
        r#"{"name":"work","event":"PreToolUse","at":"2025-12-15T07:05:45.123Z","#,
        r#""agentId":"a1","tool":"Bash","report":true,"backgroundRunning":false,"#,
        r#""source":"resume","description":"Run the tests","subject":"Write the parser","#,
        r#""pullRequest":{"url":"https://github.com/example-owner/example-repo/pull/42","#,
        r#""repo":"example-owner/example-repo","number":42}}"#
    );

    fn instant() -> Timestamp {
        Timestamp::new(1_765_782_345, 123_000_000).expect("in range")
    }

    fn full() -> SessionEvent {
        SessionEvent {
            agent_id: Some("a1".to_owned()),
            tool: Some("Bash".to_owned()),
            report: Some(true),
            background_running: Some(false),
            source: Some("resume".to_owned()),
            description: Line::new("Run the tests"),
            subject: Line::new("Write the parser"),
            pull_request: PullRequest::from_url(
                "https://github.com/example-owner/example-repo/pull/42",
            ),
            ..SessionEvent::new("work", "PreToolUse", instant())
        }
    }

    fn parse(body: &serde_json::Value) -> Result<SessionEvent, serde_json::Error> {
        SessionEvent::deserialize(body)
    }

    fn line(text: &str) -> Option<String> {
        Line::new(text).map(|line| line.as_str().to_owned())
    }

    #[test]
    fn a_minimal_event_leaves_the_absent_fields_out() {
        let event = SessionEvent::new("work", "Stop", instant());

        assert_eq!(serde_json::to_string(&event).expect("serialises"), MINIMAL);
    }

    #[test]
    fn a_full_event_is_written_in_camel_case() {
        assert_eq!(serde_json::to_string(&full()).expect("serialises"), FULL);
    }

    #[test]
    fn events_round_trip() {
        for (body, event) in [
            (MINIMAL, SessionEvent::new("work", "Stop", instant())),
            (FULL, full()),
        ] {
            assert_eq!(
                serde_json::from_str::<SessionEvent>(body).expect("parses"),
                event
            );
        }
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let body = json!({
            "name": "work",
            "event": "Stop",
            "at": "2025-12-15T07:05:45.123Z",
            "later": {"added": true},
        });

        assert_eq!(
            parse(&body).expect("parses"),
            SessionEvent::new("work", "Stop", instant())
        );
    }

    #[test]
    fn an_unknown_event_name_is_accepted_and_kept() {
        let body = json!({"name": "work", "event": "Later", "at": "2025-12-15T07:05:45.123Z"});

        let event = parse(&body).expect("parses");

        assert_eq!(event.event, "Later");
        assert_eq!(event.kind(), None);
    }

    #[test]
    fn known_event_names_are_matched() {
        for kind in HookEvent::ALL {
            assert_eq!(HookEvent::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(full().kind(), Some(HookEvent::PreToolUse));
        assert_eq!(HookEvent::from_name("stop"), None);
    }

    #[test]
    fn a_missing_or_unreadable_required_field_is_refused() {
        let whole = json!({"name": "work", "event": "Stop", "at": "2025-12-15T07:05:45.123Z"});
        for field in ["name", "event", "at"] {
            let mut body = whole.clone();
            body.as_object_mut().expect("an object").remove(field);
            assert!(parse(&body).is_err(), "without {field}");
        }
        for at in [
            json!("yesterday"),
            json!("2025-12-15T07:05:45"),
            json!(1),
            json!(null),
        ] {
            let mut body = whole.clone();
            body["at"] = at.clone();
            assert!(parse(&body).is_err(), "at {at}");
        }
    }

    #[test]
    fn descriptions_and_subjects_are_made_safe_when_parsed() {
        let body = json!({
            "name": "work",
            "event": "TaskCreated",
            "at": "2025-12-15T07:05:45.123Z",
            "description": " \r\n\t ",
            "subject": "  Write\nthe\u{1b}parser  ",
        });

        let event = parse(&body).expect("parses");

        assert_eq!(event.description, None);
        assert_eq!(event.subject, Line::new("Write the parser"));
    }

    #[test]
    fn a_pull_request_is_read_from_its_url_alone_or_not_at_all() {
        let address =
            PullRequest::from_url("https://github.com/example-owner/example-repo/pull/42");
        let url = "https://github.com/example-owner/example-repo/pull/42/files";
        let cases = [
            (json!({"url": url}), address.clone()),
            (
                json!({"url": url, "repo": "other/repo", "number": "seven"}),
                address,
            ),
            (json!(null), None),
            (json!(42), None),
            (json!(url), None),
            (json!([url]), None),
            (json!({}), None),
            (
                json!({"repo": "example-owner/example-repo", "number": 42}),
                None,
            ),
            (json!({"url": 42}), None),
            (json!({"url": null}), None),
            (
                json!({"url": "https://github.com/example-owner/example-repo/pull/new/x"}),
                None,
            ),
        ];

        for (pull_request, read) in cases {
            let body = json!({
                "name": "work",
                "event": "PostToolUse",
                "at": "2025-12-15T07:05:45.123Z",
                "pullRequest": pull_request,
            });

            let event = parse(&body).expect("parses");

            assert_eq!(event.pull_request, read, "{pull_request}");
        }
    }

    #[test]
    fn runs_of_breaks_and_controls_become_one_space() {
        assert_eq!(
            line("\n a \r\n\tb\u{0}\u{7}c\u{2028}d\u{85}\u{a0}e \n").as_deref(),
            Some("a b c d e")
        );
        assert_eq!(line(""), None);
        assert_eq!(line(" \n\u{1b}\u{7f} "), None);
    }

    #[test]
    fn a_long_text_is_cut_between_characters() {
        let longest = "é".repeat(LINE_MAX_CHARS);
        assert_eq!(line(&longest), Some(longest.clone()));
        assert_eq!(line(&format!("{longest}漢")), Some(longest));
        assert_eq!(
            line(&"🦀".repeat(LINE_MAX_CHARS + 50)),
            Some("🦀".repeat(LINE_MAX_CHARS))
        );
    }

    #[test]
    fn a_cut_after_a_space_leaves_no_trailing_space() {
        let start = "a".repeat(LINE_MAX_CHARS - 1);

        assert_eq!(line(&format!("{start}\nb")), Some(start));
    }

    #[test]
    fn replies_name_their_result() {
        for (result, body) in [
            (EventResult::Taken, r#"{"result":"taken"}"#),
            (EventResult::NoLink, r#"{"result":"no_link"}"#),
            (EventResult::Dropped, r#"{"result":"dropped"}"#),
        ] {
            let reply = SessionEventReply { result };
            assert_eq!(serde_json::to_string(&reply).expect("serialises"), body);
            assert_eq!(
                serde_json::from_str::<SessionEventReply>(body).expect("parses"),
                reply
            );
        }
    }
}
