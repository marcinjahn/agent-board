//! A session event: one hook input of a session, reduced to what the board may learn from it, as
//! the `event` command posts it to the server, and the server's reply.
//!
//! The type only ever gains fields, and a receiver ignores those it does not know, so that a
//! sender and a server of different versions understand each other.

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::dialog::{Answer, Question};
use crate::pull_request::PullRequest;
use crate::tool_call::{CallDetails, CommandLine, EditedFile, LaunchedAgent, WorkspaceMention};
use crate::{delivery_mark, time};

/// The longest [`Line`], in characters.
pub const LINE_MAX_CHARS: usize = 200;

/// The longest text of a question, in characters.
pub const QUESTION_MAX_CHARS: usize = 1000;

/// The longest description of a question's option, in characters.
pub const OPTION_DESCRIPTION_MAX_CHARS: usize = 500;

/// The longest text of an answer, in characters.
pub const ANSWER_MAX_CHARS: usize = 500;

/// The most lines an excerpt keeps.
pub const EXCERPT_MAX_LINES: usize = 5;

/// The longest excerpt, in characters.
pub const EXCERPT_MAX_CHARS: usize = 400;

/// The longest call id or reason of an interrupt an event is read with, in characters.
pub const TOKEN_MAX_CHARS: usize = 200;

/// The most calls an event names of one batch. Far more than run side by side, so that a cut, which
/// keeps the latest calls, is not expected to lose one that had a dialog.
pub const MAX_BATCH_CALLS: usize = 100;

/// The tools whose calls wait for the user.
pub const DIALOG_TOOLS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

/// The tools whose calls say in a description what they are for.
pub const DESCRIBED_TOOLS: [&str; 2] = ["Bash", "Agent"];

/// Stands where a [`Passage`] was cut.
const ELLIPSIS: char = '…';

/// The hook events the board has names for, after Claude Code's `hook_event_name`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    SessionStart,
    SessionEnd,
    UserPromptSubmit,
    Stop,
    StopFailure,
    SubagentStart,
    SubagentStop,
    Interrupt,
    Notification,
    PermissionRequest,
    PreToolUse,
    PostToolUse,
    PostToolUseFailure,
    PostToolBatch,
    TaskCreated,
    TaskCompleted,
}

impl HookEvent {
    const ALL: [Self; 16] = [
        Self::SessionStart,
        Self::SessionEnd,
        Self::UserPromptSubmit,
        Self::Stop,
        Self::StopFailure,
        Self::SubagentStart,
        Self::SubagentStop,
        Self::Interrupt,
        Self::Notification,
        Self::PermissionRequest,
        Self::PreToolUse,
        Self::PostToolUse,
        Self::PostToolUseFailure,
        Self::PostToolBatch,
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
            Self::SubagentStart => "SubagentStart",
            Self::SubagentStop => "SubagentStop",
            Self::Interrupt => "Interrupt",
            Self::Notification => "Notification",
            Self::PermissionRequest => "PermissionRequest",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::PostToolUseFailure => "PostToolUseFailure",
            Self::PostToolBatch => "PostToolBatch",
            Self::TaskCreated => "TaskCreated",
            Self::TaskCompleted => "TaskCompleted",
        }
    }
}

/// The kinds of API error that stop a turn, after the `error` of Claude Code's `StopFailure`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    RateLimit,
    ServerError,
    AuthenticationFailed,
    OauthOrgNotAllowed,
    AccountOnHold,
    BillingError,
    InvalidRequest,
    ModelNotFound,
    MaxOutputTokens,
    CloudCredentialError,
    /// Claude Code's own name of an error it cannot tell, and the board's of one it has no name
    /// for.
    Unknown,
}

impl ErrorKind {
    pub const ALL: [Self; 11] = [
        Self::RateLimit,
        Self::ServerError,
        Self::AuthenticationFailed,
        Self::OauthOrgNotAllowed,
        Self::AccountOnHold,
        Self::BillingError,
        Self::InvalidRequest,
        Self::ModelNotFound,
        Self::MaxOutputTokens,
        Self::CloudCredentialError,
        Self::Unknown,
    ];

    /// The kind Claude Code calls `name`, or `None` for one the board has no name for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// Claude Code's name of the kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RateLimit => "rate_limit",
            Self::ServerError => "server_error",
            Self::AuthenticationFailed => "authentication_failed",
            Self::OauthOrgNotAllowed => "oauth_org_not_allowed",
            Self::AccountOnHold => "account_on_hold",
            Self::BillingError => "billing_error",
            Self::InvalidRequest => "invalid_request",
            Self::ModelNotFound => "model_not_found",
            Self::MaxOutputTokens => "max_output_tokens",
            Self::CloudCredentialError => "cloud_credential_error",
            Self::Unknown => "unknown",
        }
    }

    /// What happened, in the words the user reads, or `None` when it is not known.
    #[must_use]
    pub const fn clause(self) -> Option<&'static str> {
        match self {
            Self::RateLimit => Some("the rate limit was reached"),
            Self::ServerError => Some("the API had an error or was overloaded"),
            Self::AuthenticationFailed => Some("the sign-in failed"),
            Self::OauthOrgNotAllowed => Some("the organisation does not allow this sign-in"),
            Self::AccountOnHold => Some("the account is on hold"),
            Self::BillingError => Some("there is a billing problem"),
            Self::InvalidRequest => Some("the API refused the request"),
            Self::ModelNotFound => Some("the model was not found"),
            Self::MaxOutputTokens => Some("the answer reached the output limit"),
            Self::CloudCredentialError => Some("the cloud credentials could not be loaded"),
            Self::Unknown => None,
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
        let (line, _) = one_line(text, LINE_MAX_CHARS);
        (!line.is_empty()).then_some(Self(line))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `text` as one line of at most `max_chars` characters, every run of whitespace and control
/// characters as one space and none at the ends, and whether anything was cut.
pub(crate) fn one_line(text: &str, max_chars: usize) -> (String, bool) {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let mut line = words.join(" ");
    let end = line.char_indices().nth(max_chars).map(|(end, _)| end);
    if let Some(end) = end {
        line.truncate(end);
        // The cut can fall right after a space.
        line.truncate(line.trim_end().len());
    }
    (line, end.is_some())
}

/// Text of several lines that is safe to send and show: its lines end in `\n`, it has no other
/// control characters and no space at the end of a line, and it is never empty.
///
/// Making a passage of a passage's own text, the same way, changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Passage(String);

impl Passage {
    /// The start of `text`, at most `max_chars` characters of it, with every run of blank lines
    /// as one and none at the ends. A cut text ends in `…`, which counts within the limit. `None`
    /// when nothing is left.
    #[must_use]
    pub fn from_start(text: &str, max_chars: usize) -> Option<Self> {
        let mut passage = String::new();
        let mut after_blank = false;
        for line in safe_lines(text) {
            if line.is_empty() {
                after_blank = true;
                continue;
            }
            if !passage.is_empty() {
                passage.push_str(if after_blank { "\n\n" } else { "\n" });
            }
            after_blank = false;
            passage.push_str(&line);
        }
        if passage.chars().nth(max_chars).is_some() {
            let (end, _) = passage.char_indices().nth(max_chars.checked_sub(1)?)?;
            passage.truncate(end);
            passage.truncate(passage.trim_end().len());
            passage.push(ELLIPSIS);
        }
        (!passage.is_empty()).then_some(Self(passage))
    }

    /// The end of `text`: of its lines that are not blank the last [`EXCERPT_MAX_LINES`], and of
    /// those at most [`EXCERPT_MAX_CHARS`] characters, beginning at a word. `…` stands in front,
    /// within the limit, when anything but blank lines was cut. `None` when nothing is left.
    #[must_use]
    pub fn excerpt(text: &str) -> Option<Self> {
        let lines: Vec<String> = safe_lines(text).filter(|line| !line.is_empty()).collect();
        let first = lines.len().saturating_sub(EXCERPT_MAX_LINES);
        let tail = lines[first..].join("\n");
        if tail.is_empty() {
            return None;
        }
        if first == 0 && tail.chars().count() <= EXCERPT_MAX_CHARS {
            return Some(Self(tail));
        }
        let kept = end_from_a_word(&tail, EXCERPT_MAX_CHARS - 1);
        Some(Self(format!("{ELLIPSIS}{kept}")))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The lines of `text`, whatever ends them, each without control characters (a tab is a space)
/// and without space at its end.
fn safe_lines(text: &str) -> impl Iterator<Item = String> {
    text.split("\r\n")
        .flat_map(|part| part.split(['\r', '\n', '\u{85}', '\u{2028}', '\u{2029}']))
        .map(|line| {
            let mut safe: String = line
                .chars()
                .map(|c| if c == '\t' { ' ' } else { c })
                .filter(|c| !c.is_control())
                .collect();
            safe.truncate(safe.trim_end().len());
            safe
        })
}

/// The end of `text`, at most `max_chars` characters long, that does not begin inside a word. A
/// word longer than that is cut.
fn end_from_a_word(text: &str, max_chars: usize) -> &str {
    let Some((start, _)) = text.char_indices().rev().nth(max_chars.saturating_sub(1)) else {
        return text;
    };
    let (before, end) = text.split_at(start);
    if before.is_empty() {
        end
    } else if before.ends_with(char::is_whitespace) {
        end.trim_start()
    } else {
        end.find(char::is_whitespace)
            .map_or(end, |space| end[space..].trim_start())
    }
}

/// One call of a batch whose calls are all over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCall {
    tool: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    call_id: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    refused: bool,
    /// Whether the call ended in an error of the tool itself.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
    /// Whether the permission rules denied the call, without the user being asked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub denied: bool,
    #[serde(flatten)]
    pub details: CallDetails,
}

impl BatchCall {
    /// A call of `tool`, or `None` when that is no usable name. A call id that is not usable is
    /// left out. `refused` says whether the user refused the call in its dialog.
    #[must_use]
    pub fn new(tool: &str, call_id: Option<&str>, refused: bool) -> Option<Self> {
        Some(Self {
            tool: token(tool)?,
            call_id: call_id.and_then(token),
            refused,
            failed: false,
            denied: false,
            details: CallDetails::default(),
        })
    }

    /// The last [`MAX_BATCH_CALLS`] of `calls`, in their order.
    #[must_use]
    pub fn latest(calls: impl IntoIterator<Item = Self>) -> Vec<Self> {
        let mut calls: Vec<Self> = calls.into_iter().collect();
        calls.drain(..calls.len().saturating_sub(MAX_BATCH_CALLS));
        calls
    }

    fn from_value(value: &Value) -> Option<Self> {
        let is_set = |mark: &str| value.get(mark) == Some(&Value::Bool(true));
        let call = Self::new(
            value.get("tool")?.as_str()?,
            value.get("callId").and_then(Value::as_str),
            is_set("refused"),
        )?;
        Some(Self {
            failed: is_set("failed"),
            denied: is_set("denied"),
            details: CallDetails::from_value(value),
            ..call
        })
    }

    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }

    #[must_use]
    pub fn call_id(&self) -> Option<&str> {
        self.call_id.as_deref()
    }

    #[must_use]
    pub const fn is_refused(&self) -> bool {
        self.refused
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
    /// How many background tasks still run at the end of a turn.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub background_count: Option<u64>,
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
    /// The id of the call the event is about.
    #[serde(
        default,
        deserialize_with = "optional_token",
        skip_serializing_if = "Option::is_none"
    )]
    pub call_id: Option<String>,
    /// The questions a call asks.
    #[serde(
        default,
        deserialize_with = "questions",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub questions: Vec<Question>,
    /// The answers a call's questions got.
    #[serde(
        default,
        deserialize_with = "answers",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub answers: Vec<Answer>,
    /// Why a turn was interrupted, as given.
    #[serde(
        default,
        deserialize_with = "optional_token",
        skip_serializing_if = "Option::is_none"
    )]
    pub reason: Option<String>,
    /// The kind of API error a turn stopped on.
    #[serde(
        default,
        deserialize_with = "optional_error_kind",
        skip_serializing_if = "Option::is_none"
    )]
    pub error_kind: Option<ErrorKind>,
    /// The end of the session's last message.
    #[serde(
        default,
        deserialize_with = "optional_excerpt",
        skip_serializing_if = "Option::is_none"
    )]
    pub excerpt: Option<Passage>,
    /// The calls of a batch, in their order.
    #[serde(
        default,
        deserialize_with = "batch_calls",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub batch: Vec<BatchCall>,
    /// The jj workspaces a call names.
    #[serde(
        default,
        deserialize_with = "workspaces",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub workspaces: Vec<WorkspaceMention>,
    /// The file a call edits or writes.
    #[serde(
        default,
        deserialize_with = "optional_file",
        skip_serializing_if = "Option::is_none"
    )]
    pub file: Option<EditedFile>,
    /// The command a call runs.
    #[serde(
        default,
        deserialize_with = "optional_command",
        skip_serializing_if = "Option::is_none"
    )]
    pub command: Option<CommandLine>,
    /// How long a call took, in milliseconds.
    #[serde(
        default,
        deserialize_with = "optional_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<u64>,
    /// Whether a failed call was interrupted.
    #[serde(
        default,
        deserialize_with = "mark",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub interrupted: bool,
    /// The agent a call launched.
    #[serde(
        default,
        deserialize_with = "optional_launched",
        skip_serializing_if = "Option::is_none"
    )]
    pub launched: Option<LaunchedAgent>,
    /// Whether the call entered a jj workspace.
    #[serde(
        default,
        deserialize_with = "mark",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub entered: bool,
    /// Whether the hook's input broke off or was damaged, so that nothing else is known of it.
    #[serde(
        default,
        deserialize_with = "mark",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub unreadable: bool,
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
            background_count: None,
            source: None,
            description: None,
            subject: None,
            pull_request: None,
            marks: Vec::new(),
            call_id: None,
            questions: Vec::new(),
            answers: Vec::new(),
            reason: None,
            error_kind: None,
            excerpt: None,
            batch: Vec::new(),
            workspaces: Vec::new(),
            file: None,
            command: None,
            duration_ms: None,
            interrupted: false,
            launched: None,
            entered: false,
            unreadable: false,
        }
    }

    /// Which event this is, or `None` for one the board has no name for.
    #[must_use]
    pub fn kind(&self) -> Option<HookEvent> {
        HookEvent::from_name(&self.event)
    }

    /// Whether the event is known to be of the session's own thread. One that could not be read to
    /// its end may be a subagent's.
    #[must_use]
    pub const fn is_of_own_thread(&self) -> bool {
        self.agent_id.is_none() && !self.unreadable
    }

    /// Whether the event tells only what an agent of the session does, and nothing of the
    /// session's state, its dialogs or its pull requests.
    #[must_use]
    pub fn tells_only_of_task_activity(&self) -> bool {
        let tool = self.tool.as_deref();
        let is_dialog = tool.is_some_and(|tool| DIALOG_TOOLS.contains(&tool));
        self.unreadable
            || match self.kind() {
                Some(HookEvent::SubagentStart) => true,
                Some(HookEvent::PreToolUse) => {
                    !is_dialog && !tool.is_some_and(|tool| DESCRIBED_TOOLS.contains(&tool))
                }
                Some(HookEvent::PostToolUse) => !is_dialog && self.pull_request.is_none(),
                Some(HookEvent::PostToolUseFailure) => self.pull_request.is_none(),
                _ => false,
            }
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
    /// nothing of it was recorded.
    Dropped,
}

/// The server's reply to a session event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEventReply {
    pub result: EventResult,
    /// Whether the server asks for the session's registration report, as the session is not live.
    #[serde(
        rename = "reportWanted",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub report_wanted: bool,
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

/// `text` when it has 1 to [`TOKEN_MAX_CHARS`] characters: cut short, it would name something else.
pub(crate) fn token(text: &str) -> Option<String> {
    (!text.is_empty() && text.chars().nth(TOKEN_MAX_CHARS).is_none()).then(|| text.to_owned())
}

/// A value that is not a usable text is absent, rather than a reason to refuse the event.
fn optional_token<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(token))
}

/// A value that is none of the names is absent, rather than a reason to refuse what holds it.
pub(crate) fn optional_error_kind<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ErrorKind>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(ErrorKind::from_name))
}

fn questions<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Question>, D::Error> {
    Value::deserialize(deserializer).map(|value| Question::list_from(&value))
}

fn answers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Answer>, D::Error> {
    Value::deserialize(deserializer).map(|value| Answer::list_from(&value))
}

/// The usable calls of a list, none when the value is not one.
fn batch_calls<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<BatchCall>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let calls = value.as_array().into_iter().flatten();
    Ok(BatchCall::latest(calls.filter_map(BatchCall::from_value)))
}

fn workspaces<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<WorkspaceMention>, D::Error> {
    Value::deserialize(deserializer).map(|value| WorkspaceMention::list_from(&value))
}

fn optional_file<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<EditedFile>, D::Error> {
    Value::deserialize(deserializer).map(|value| EditedFile::from_value(&value))
}

fn optional_command<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<CommandLine>, D::Error> {
    Value::deserialize(deserializer).map(|value| CommandLine::from_value(&value))
}

fn optional_launched<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<LaunchedAgent>, D::Error> {
    Value::deserialize(deserializer).map(|value| LaunchedAgent::from_value(&value))
}

fn optional_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    Value::deserialize(deserializer).map(|value| value.as_u64())
}

/// Set by `true` alone.
fn mark<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Value::deserialize(deserializer).map(|value| value == Value::Bool(true))
}

fn optional_excerpt<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Passage>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(Passage::excerpt))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::dialog::QuestionOption;
    use crate::tool_call::{
        COMMAND_MAX_CHARS, LaunchStatus, MAX_WORKSPACES, PATH_MAX_CHARS, WorkspaceUse,
    };

    const MINIMAL: &str = r#"{"name":"work","event":"Stop","at":"2025-12-15T07:05:45.123Z"}"#;

    const FULL: &str = concat!(
        r#"{"name":"work","event":"PreToolUse","at":"2025-12-15T07:05:45.123Z","#,
        r#""agentId":"a1","tool":"Bash","report":true,"backgroundRunning":false,"#,
        r#""backgroundCount":2,"source":"resume","description":"Run the tests","subject":"Write the parser","#,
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
            background_count: Some(2),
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
    fn a_kind_of_error_is_written_and_read_by_its_name() {
        for kind in ErrorKind::ALL {
            let event = SessionEvent {
                error_kind: Some(kind),
                ..SessionEvent::new("work", "StopFailure", instant())
            };

            let sent = serde_json::to_value(&event).expect("serialises");

            assert_eq!(
                sent,
                json!({
                    "name": "work",
                    "event": "StopFailure",
                    "at": "2025-12-15T07:05:45.123Z",
                    "errorKind": kind.as_str(),
                })
            );
            assert_eq!(parse(&sent).expect("parses"), event);
        }
    }

    #[test]
    fn a_kind_of_error_that_is_none_of_the_names_reads_as_absent() {
        for value in [
            json!(null),
            json!("later_kind"),
            json!("RateLimit"),
            json!(""),
            json!(429),
            json!({"rate_limit": true}),
        ] {
            let event = event_with("errorKind", value.clone());

            assert_eq!(event, full(), "{value}");
        }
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

    fn start_of(text: &str, max_chars: usize) -> Option<String> {
        let passage = Passage::from_start(text, max_chars)?;
        assert_eq!(
            Passage::from_start(passage.as_str(), max_chars).as_ref(),
            Some(&passage),
            "applied twice"
        );
        Some(passage.as_str().to_owned())
    }

    fn excerpt_of(text: &str) -> Option<String> {
        let passage = Passage::excerpt(text)?;
        assert_eq!(
            Passage::excerpt(passage.as_str()).as_ref(),
            Some(&passage),
            "applied twice"
        );
        Some(passage.as_str().to_owned())
    }

    #[test]
    fn a_passage_keeps_its_lines_and_loses_what_is_unsafe() {
        let text =
            "\r\n \n  one\ttwo \t\r\n\u{1b}[1mthree\u{0}\u{7f}\rfour\u{2028}five\u{85}six\n\n";

        assert_eq!(
            start_of(text, 100).as_deref(),
            Some("  one two\n[1mthree\nfour\nfive\nsix")
        );
        assert_eq!(
            excerpt_of(text).as_deref(),
            Some("  one two\n[1mthree\nfour\nfive\nsix")
        );
    }

    #[test]
    fn a_passage_is_never_empty() {
        for text in ["", " \r\n\t\n ", "\u{0}\u{1b}\n\u{7f}"] {
            assert_eq!(start_of(text, 100), None, "{text:?}");
            assert_eq!(excerpt_of(text), None, "{text:?}");
        }
        assert_eq!(start_of("a", 0), None);
    }

    #[test]
    fn a_start_keeps_one_blank_line_of_a_run() {
        assert_eq!(
            start_of("a\r\n\r\n \t\r\n\r\nb\nc\n\nd", 100).as_deref(),
            Some("a\n\nb\nc\n\nd")
        );
    }

    #[test]
    fn a_start_is_cut_between_characters_and_within_the_limit() {
        assert_eq!(start_of("é漢🦀a", 5).as_deref(), Some("é漢🦀a"));
        assert_eq!(start_of("é漢🦀ab", 5).as_deref(), Some("é漢🦀ab"));
        assert_eq!(start_of("é漢🦀abc", 5).as_deref(), Some("é漢🦀a…"));

        let longest = "🦀".repeat(QUESTION_MAX_CHARS);
        assert_eq!(
            start_of(&longest, QUESTION_MAX_CHARS),
            Some(longest.clone())
        );
        assert_eq!(
            start_of(&format!("{longest}é"), QUESTION_MAX_CHARS),
            Some(format!("{}…", "🦀".repeat(QUESTION_MAX_CHARS - 1)))
        );
    }

    #[test]
    fn a_start_cut_after_a_line_end_leaves_no_space_before_the_mark() {
        assert_eq!(start_of("ab \n\ncd", 5).as_deref(), Some("ab…"));
    }

    #[test]
    fn an_excerpt_drops_blank_lines_and_keeps_the_last_lines() {
        assert_eq!(
            excerpt_of("1\r\n\r\n2\n \n3\n4\n\n5\n").as_deref(),
            Some("1\n2\n3\n4\n5")
        );
        assert_eq!(
            excerpt_of("1\n2\n3\n4\n5\n  6").as_deref(),
            Some("…2\n3\n4\n5\n  6")
        );
    }

    #[test]
    fn an_excerpt_is_cut_within_the_limit() {
        for length in [EXCERPT_MAX_CHARS - 1, EXCERPT_MAX_CHARS] {
            let text = "é".repeat(length);
            assert_eq!(excerpt_of(&text), Some(text.clone()));
        }
        assert_eq!(
            excerpt_of(&"é".repeat(EXCERPT_MAX_CHARS + 1)),
            Some(format!("…{}", "é".repeat(EXCERPT_MAX_CHARS - 1)))
        );
    }

    #[test]
    fn an_excerpt_begins_at_a_word() {
        let end = "漢".repeat(EXCERPT_MAX_CHARS - 10);

        // The limit falls inside the first word.
        assert_eq!(
            excerpt_of(&format!("{} middle {end}", "a".repeat(20))),
            Some(format!("…middle {end}"))
        );
        assert_eq!(
            excerpt_of(&format!("start abcdefghijklm {end}")),
            Some(format!("…{end}"))
        );
        // The limit falls on the first letter of a word.
        let word = "b".repeat(EXCERPT_MAX_CHARS - 1);
        assert_eq!(
            excerpt_of(&format!("start {word}")),
            Some(format!("…{word}"))
        );
    }

    #[test]
    fn the_mark_for_dropped_lines_counts_within_the_limit() {
        // Five lines that are exactly as long as an excerpt may be.
        let last = "x".repeat(EXCERPT_MAX_CHARS - 8);

        let cut = excerpt_of(&format!("gone\n1\n2\n3\n4\n{last}"));

        assert_eq!(cut, Some(format!("…2\n3\n4\n{last}")));
    }

    fn event_with(field: &str, value: serde_json::Value) -> SessionEvent {
        let mut body: serde_json::Value = serde_json::from_str(FULL).expect("an object");
        body[field] = value;
        parse(&body).expect("parses")
    }

    const DIALOG: &str = concat!(
        r#"{"name":"work","event":"PostToolUse","at":"2025-12-15T07:05:45.123Z","#,
        r#""tool":"AskUserQuestion","callId":"toolu_1","#,
        r#""questions":[{"question":"Which one?","options":"#,
        r#"[{"label":"A","description":"The first"},{"label":"B"}]}],"#,
        r#""answers":[{"question":"Which one?","answer":"A"}],"#,
        r#""reason":"stop","excerpt":"Done.\nShall I go on?"}"#
    );

    fn dialog() -> SessionEvent {
        let options = [("A", Some("The first")), ("B", None)]
            .into_iter()
            .filter_map(|(label, description)| QuestionOption::new(label, description))
            .collect();
        SessionEvent {
            tool: Some("AskUserQuestion".to_owned()),
            call_id: Some("toolu_1".to_owned()),
            questions: Question::new("Which one?", options).into_iter().collect(),
            answers: Answer::new("Which one?", "A").into_iter().collect(),
            reason: Some("stop".to_owned()),
            excerpt: Passage::excerpt("Done.\nShall I go on?"),
            ..SessionEvent::new("work", "PostToolUse", instant())
        }
    }

    fn batch_call(tool: &str, call_id: Option<&str>, refused: bool) -> BatchCall {
        BatchCall::new(tool, call_id, refused).expect("a call")
    }

    #[test]
    fn an_event_of_a_batch_round_trips() {
        const BATCH: &str = concat!(
            r#"{"name":"work","event":"PostToolBatch","at":"2025-12-15T07:05:45.123Z","#,
            r#""batch":[{"tool":"Bash"},"#,
            r#"{"tool":"ExitPlanMode","callId":"toolu_1","refused":true}]}"#
        );
        let event = SessionEvent {
            batch: vec![
                batch_call("Bash", None, false),
                batch_call("ExitPlanMode", Some("toolu_1"), true),
            ],
            ..SessionEvent::new("work", "PostToolBatch", instant())
        };

        assert_eq!(serde_json::to_string(&event).expect("serialises"), BATCH);
        assert_eq!(
            serde_json::from_str::<SessionEvent>(BATCH).expect("parses"),
            event
        );
    }

    #[test]
    fn of_a_batch_only_what_is_usable_is_read() {
        let too_long = "x".repeat(TOKEN_MAX_CHARS + 1);
        let event = event_with(
            "batch",
            json!([
                {"tool": 7, "callId": "toolu_1"},
                {"tool": too_long},
                {"callId": "toolu_1", "refused": true},
                {"tool": "Bash", "callId": too_long, "refused": "yes"},
                {"tool": "Write", "callId": 7, "refused": true, "later": {}},
            ]),
        );

        assert_eq!(
            event.batch,
            [
                batch_call("Bash", None, false),
                batch_call("Write", None, true)
            ]
        );
    }

    #[test]
    fn the_latest_calls_of_a_batch_are_kept() {
        let calls: Vec<_> = (0..MAX_BATCH_CALLS + 2)
            .map(|n| json!({"tool": n.to_string()}))
            .collect();

        let batch = event_with("batch", json!(calls)).batch;

        assert_eq!(batch.len(), MAX_BATCH_CALLS);
        assert_eq!(batch[0].tool(), "2");
    }

    #[test]
    fn an_event_of_a_dialog_round_trips() {
        assert_eq!(
            serde_json::to_string(&dialog()).expect("serialises"),
            DIALOG
        );
        assert_eq!(
            serde_json::from_str::<SessionEvent>(DIALOG).expect("parses"),
            dialog()
        );
    }

    #[test]
    fn an_event_without_the_dialog_fields_is_written_as_it_was_read() {
        for body in [MINIMAL, FULL] {
            let event: SessionEvent = serde_json::from_str(body).expect("parses");

            assert_eq!(serde_json::to_string(&event).expect("serialises"), body);
        }
    }

    #[test]
    fn a_dialog_field_of_the_wrong_shape_reads_as_absent() {
        let wrong = [
            json!(null),
            json!(true),
            json!(7),
            json!(""),
            json!({}),
            json!([]),
            json!([null, 7, "text", {}]),
        ];
        for field in [
            "callId",
            "questions",
            "answers",
            "reason",
            "excerpt",
            "batch",
        ] {
            for value in &wrong {
                assert_eq!(event_with(field, value.clone()), full(), "{field}: {value}");
            }
        }
        for field in ["questions", "answers", "batch"] {
            assert_eq!(event_with(field, json!("text")), full(), "{field}");
        }
    }

    #[test]
    fn a_call_id_and_a_reason_that_are_too_long_read_as_absent() {
        let longest = "é".repeat(TOKEN_MAX_CHARS);
        let longer = format!("{longest}é");

        for (value, read) in [(&longest, Some(&longest)), (&longer, None)] {
            assert_eq!(event_with("callId", json!(value)).call_id.as_ref(), read);
            assert_eq!(event_with("reason", json!(value)).reason.as_ref(), read);
        }
    }

    fn mention(directory: &str, how: WorkspaceUse) -> WorkspaceMention {
        WorkspaceMention::new(directory, how).expect("a workspace")
    }

    #[test]
    fn an_event_of_a_call_round_trips() {
        const CALL: &str = concat!(
            r#"{"name":"work","event":"PostToolUse","at":"2025-12-15T07:05:45.123Z","#,
            r#""workspaces":[{"directory":"/w/one","how":"entered"},"#,
            r#"{"directory":"/w/two","how":"edited"},{"directory":"/w/three","how":"named"}],"#,
            r#""file":{"inWorkspace":{"directory":"/w/two","path":"src/a.rs"}},"#,
            r#""command":{"text":"cargo test"},"durationMs":12,"interrupted":true,"#,
            r#""launched":{"agentId":"b1","status":"async_launched"},"#,
            r#""entered":true,"unreadable":true}"#
        );
        let event = SessionEvent {
            workspaces: vec![
                mention("/w/one", WorkspaceUse::Entered),
                mention("/w/two", WorkspaceUse::Edited),
                mention("/w/three", WorkspaceUse::Named),
            ],
            file: EditedFile::in_workspace("/w/two", "src/a.rs"),
            command: CommandLine::new("cargo test"),
            duration_ms: Some(12),
            interrupted: true,
            launched: LaunchedAgent::new("b1", LaunchStatus::AsyncLaunched),
            entered: true,
            unreadable: true,
            ..SessionEvent::new("work", "PostToolUse", instant())
        };

        assert_eq!(serde_json::to_string(&event).expect("serialises"), CALL);
        assert_eq!(
            serde_json::from_str::<SessionEvent>(CALL).expect("parses"),
            event
        );
    }

    #[test]
    fn what_a_batch_tells_of_its_calls_round_trips() {
        let calls = json!([
            {
                "tool": "Edit",
                "failed": true,
                "workspaces": [{"directory": "/w/one", "how": "edited"}],
                "file": "outside",
            },
            {
                "tool": "Bash",
                "denied": true,
                "description": "Run the tests",
                "command": {"text": "cargo test", "cut": true},
            },
        ]);

        let batch = event_with("batch", calls.clone()).batch;

        assert!(batch[0].failed && !batch[0].denied);
        assert_eq!(batch[0].details.file, Some(EditedFile::Outside));
        assert!(batch[1].denied && !batch[1].failed);
        assert_eq!(serde_json::to_value(&batch).expect("serialises"), calls);
    }

    #[test]
    fn a_field_of_a_call_with_the_wrong_shape_reads_as_absent() {
        let wrong = [
            json!(null),
            json!("text"),
            json!(-1),
            json!({}),
            json!([]),
            json!([null, 7, "text", {}]),
            json!({"text": 7, "agentId": "b1", "status": "later", "inWorkspace": 7}),
        ];
        for field in [
            "workspaces",
            "file",
            "command",
            "durationMs",
            "interrupted",
            "launched",
            "entered",
            "unreadable",
        ] {
            for value in &wrong {
                assert_eq!(event_with(field, value.clone()), full(), "{field}: {value}");
            }
        }
    }

    #[test]
    fn a_background_count_that_is_no_count_reads_as_absent() {
        for value in [json!(null), json!("2"), json!(-1), json!(1.5), json!(true)] {
            let event = event_with("backgroundCount", value.clone());
            assert_eq!(event.background_count, None, "{value}");
            assert_eq!(event.background_running, Some(false), "{value}");
        }
    }

    #[test]
    fn what_is_received_of_a_call_is_limited_again() {
        let too_long = format!("/{}", "x".repeat(PATH_MAX_CHARS));
        let mut workspaces: Vec<_> = (0..MAX_WORKSPACES + 2)
            .map(|n| json!({"directory": format!("/w/{n}"), "how": "named"}))
            .collect();
        workspaces.push(json!({"directory": "/w/0", "how": "edited"}));
        workspaces.push(json!({"directory": "w/one", "how": "entered"}));
        workspaces.push(json!({"directory": too_long, "how": "entered"}));

        let read = event_with("workspaces", json!(workspaces)).workspaces;

        assert_eq!(read.len(), MAX_WORKSPACES);
        assert_eq!(read[0], mention("/w/0", WorkspaceUse::Edited));
        assert_eq!(read[1], mention("/w/1", WorkspaceUse::Named));

        for file in [
            json!({"inWorkspace": {"directory": "w/one", "path": "a"}}),
            json!({"inWorkspace": {"directory": "/w/one", "path": too_long}}),
        ] {
            assert_eq!(event_with("file", file).file, None);
        }

        let longest = "é".repeat(COMMAND_MAX_CHARS);
        for (sent, text, is_cut) in [
            (json!({"text": "a\n b"}), "a b", false),
            (json!({"text": "a", "cut": true}), "a", true),
            (json!({"text": format!("{longest}é")}), &*longest, true),
        ] {
            let command = event_with("command", sent).command.expect("a command");
            assert_eq!((command.text(), command.is_cut()), (text, is_cut));
        }
    }

    #[test]
    fn an_event_that_tells_only_of_task_activity_is_told_from_the_others() {
        let of = |event: &str, tool: Option<&str>| SessionEvent {
            tool: tool.map(str::to_owned),
            ..SessionEvent::new("work", event, instant())
        };
        for (event, tool, only) in [
            ("SubagentStart", None, true),
            ("PreToolUse", Some("Read"), true),
            ("PreToolUse", Some("Edit"), true),
            ("PreToolUse", Some("Bash"), false),
            ("PreToolUse", Some("Agent"), false),
            ("PreToolUse", Some("AskUserQuestion"), false),
            ("PreToolUse", Some("ExitPlanMode"), false),
            ("PostToolUse", Some("Bash"), true),
            ("PostToolUse", None, true),
            ("PostToolUse", Some("AskUserQuestion"), false),
            ("PostToolUse", Some("ExitPlanMode"), false),
            ("PostToolUseFailure", Some("Bash"), true),
            ("PostToolBatch", None, false),
            ("PermissionRequest", Some("Read"), false),
            ("SubagentStop", None, false),
            ("Stop", None, false),
            ("Later", Some("Read"), false),
        ] {
            let event = of(event, tool);
            assert_eq!(event.tells_only_of_task_activity(), only, "{event:?}");
        }
        for event in ["PostToolUse", "PostToolUseFailure"] {
            let opened = SessionEvent {
                pull_request: full().pull_request,
                ..of(event, Some("Bash"))
            };
            assert!(!opened.tells_only_of_task_activity(), "{event}");
        }
        let unreadable = SessionEvent {
            unreadable: true,
            ..of("Stop", None)
        };
        assert!(unreadable.tells_only_of_task_activity());
    }

    #[test]
    fn a_received_excerpt_is_limited_again() {
        let event = event_with("excerpt", json!("1\n2\n\n3\n4\n5\n6\u{7}"));

        assert_eq!(event.excerpt, Passage::excerpt("…2\n3\n4\n5\n6"));
    }

    #[test]
    fn replies_name_their_result_and_only_a_wish_for_a_report() {
        for (result, report_wanted, body) in [
            (EventResult::Taken, false, r#"{"result":"taken"}"#),
            (EventResult::NoLink, false, r#"{"result":"no_link"}"#),
            (EventResult::Dropped, false, r#"{"result":"dropped"}"#),
            (
                EventResult::Taken,
                true,
                r#"{"result":"taken","reportWanted":true}"#,
            ),
            (
                EventResult::Dropped,
                true,
                r#"{"result":"dropped","reportWanted":true}"#,
            ),
        ] {
            let reply = SessionEventReply {
                result,
                report_wanted,
            };
            assert_eq!(serde_json::to_string(&reply).expect("serialises"), body);
            assert_eq!(
                serde_json::from_str::<SessionEventReply>(body).expect("parses"),
                reply
            );
        }
    }
}
