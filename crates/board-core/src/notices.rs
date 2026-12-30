//! Which notices a session of the board may notify of, and what each says.
//!
//! The page raises browser notifications by the same rules, in `notification-rules.ts`; the cases
//! in `web/tests/fixtures/notices/` hold both to them. A session is taken as the JSON the board's
//! payload has for it, and as in the page no field is taken to be well formed. No text here comes
//! from the session's excerpt, its directory or anything else its terminal shows, but the one line
//! that says what a dialog waits for.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::{Fields, Item};
use crate::derived_state::DialogKind;
use crate::json::is_truthy;
use crate::paused_and_silenced::PausedAndSilenced;
use crate::session_event::ErrorKind;
use crate::time;

pub(crate) const BLOCKED_TEXT: &str = "Blocked in the terminal";
const TURN_ENDED_TEXT: &str = "Its turn ended";
const STOPPED_TEXT: &str = "Stopped on an error";
const WORKING_AGAIN_TEXT: &str = "Paused, but working again";
/// What the board calls a session it shows no title for.
pub const UNTITLED_SESSION: &str = "Untitled session";
const UNTITLED_ITEM: &str = "Untitled item";

/// What a notice is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Items that need the user.
    Items,
    /// Reports the user has not read.
    Reports,
    /// A dialog that blocks the session in its terminal.
    Blocked,
    /// A turn that stopped on an API error.
    Error,
    /// A turn that finished.
    Turn,
    /// A paused session that works again.
    #[serde(rename = "workingAgain")]
    WorkingAgain,
}

impl Kind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Items => "items",
            Self::Reports => "reports",
            Self::Blocked => "blocked",
            Self::Error => "error",
            Self::Turn => "turn",
            Self::WorkingAgain => "workingAgain",
        }
    }
}

/// One thing that can make a notice new.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub key: String,
    pub id: String,
    pub text: String,
    /// How long the item waits, `None` for an entry that is of no item.
    #[serde(skip)]
    pub waiting: Option<Waiting>,
}

/// What tells how long an item waits for the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waiting {
    created_at: Option<String>,
    seq: i64,
}

impl Waiting {
    fn of(item: &Item<&Fields>) -> Self {
        Self {
            created_at: item.created_at().map(str::to_owned),
            seq: item.seq(),
        }
    }

    /// Orders what waits longer first. An item without a creation time was written before items
    /// had one, so it is older than any that has; the number of its last write is all that tells
    /// its age.
    fn compare(&self, other: &Self) -> Ordering {
        match (&self.created_at, &other.created_at) {
            (None, None) => self.seq.cmp(&other.seq),
            (own, others) => own.cmp(others),
        }
    }
}

/// What one session may notify of in one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub sid: String,
    pub title: String,
    pub kind: Kind,
    /// All the keys the notice is known by: those of its entries, and before them any other.
    pub keys: Vec<String>,
    pub entries: Vec<Entry>,
}

/// What a notification of a notice shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub title: String,
    pub body: String,
    /// Lets a notification replace an earlier one of the same things.
    pub tag: String,
    pub sid: String,
    /// The view a click opens, `None` for the one remembered for the session.
    pub view: Option<&'static str>,
    /// The item a click opens: of several, the one that has waited longest.
    pub item: Option<String>,
}

impl Notice {
    fn new(session: &Session<'_>, kind: Kind, entries: Vec<Entry>) -> Self {
        Self {
            sid: session.id.to_owned(),
            title: session.title(),
            kind,
            keys: entries.iter().map(|entry| entry.key.clone()).collect(),
            entries,
        }
    }

    /// The notice with only the entries whose key `picks`, `None` when that is none. It keeps the
    /// keys that are no entry's.
    #[must_use]
    pub fn with_entries(&self, picks: impl Fn(&str) -> bool) -> Option<Self> {
        let (entries, others): (Vec<Entry>, Vec<Entry>) = self
            .entries
            .iter()
            .cloned()
            .partition(|entry| picks(&entry.key));
        if entries.is_empty() {
            return None;
        }
        let left_out = |key: &String| others.iter().any(|entry| entry.key == *key);
        Some(Self {
            keys: self
                .keys
                .iter()
                .filter(|key| !left_out(key))
                .cloned()
                .collect(),
            entries,
            ..self.clone()
        })
    }

    /// What the notification of this notice shows.
    #[must_use]
    pub fn shown(&self) -> Shown {
        let mut ids: Vec<&str> = self.entries.iter().map(|entry| entry.id.as_str()).collect();
        ids.sort_unstable();
        let ids = ids.join(",");
        let tag = match self.kind {
            Kind::Items => format!("agent-board {} {ids}", self.sid),
            Kind::Reports | Kind::Blocked | Kind::Error | Kind::Turn | Kind::WorkingAgain => {
                format!("agent-board {} {} {ids}", self.sid, self.kind.as_str())
            }
        };
        let body = match (self.kind, self.entries.len()) {
            (Kind::Items, count @ 2..) => format!("{count} items need you"),
            (Kind::Reports, count @ 2..) => format!("{count} reports to read"),
            _ => self
                .entries
                .last()
                .map_or_default(|entry| entry.text.clone()),
        };
        Shown {
            title: self.title.clone(),
            body,
            tag,
            sid: self.sid.clone(),
            view: (self.kind == Kind::Blocked).then_some("control"),
            item: self.longest_waiting().map(str::to_owned),
        }
    }

    fn longest_waiting(&self) -> Option<&str> {
        self.entries
            .iter()
            .filter_map(|entry| Some((entry.waiting.as_ref()?, entry.id.as_str())))
            .min_by(|(a, a_id), (b, b_id)| a.compare(b).then_with(|| compare_ids(a_id, b_id)))
            .map(|(_, id)| id)
    }
}

/// The notices of one session of the board's payload: of its items, its reports, its block, its
/// stop on an error, its finished turn and its work under a pause, in that order. A session that
/// is archived, silenced or not live has none, and the turns of one with a pause stop and finish
/// without a notice.
#[must_use]
pub fn notices(session: &Value) -> Vec<Notice> {
    let Some(fields) = session.as_object() else {
        return Vec::new();
    };
    let is_set = |key: &str| fields.get(key).is_some_and(is_truthy);
    if is_set("archived") || !is_set("live") {
        return Vec::new();
    }
    let control = PausedAndSilenced::of(fields);
    if control.is_silenced {
        return Vec::new();
    }
    let session = Session {
        id: str_of(fields.get("id")),
        fields,
    };
    [
        session.notice_of_items(Kind::Items, Item::awaits_user),
        session.notice_of_items(Kind::Reports, Item::is_unread_report),
        session.blocked_notice(),
        session.error_notice().filter(|_| control.pause.is_none()),
        session.turn_notice().filter(|_| control.pause.is_none()),
        session.working_again_notice(&control),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// That a session's last turn stopped on an API error, with the kind if it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StopOnError {
    kind: Option<ErrorKind>,
}

impl StopOnError {
    pub(crate) fn text(self) -> String {
        self.kind.and_then(ErrorKind::clause).map_or_else(
            || STOPPED_TEXT.to_owned(),
            |clause| format!("{STOPPED_TEXT}: {clause}"),
        )
    }
}

/// A session of the payload that is on the board.
pub(crate) struct Session<'a> {
    pub(crate) id: &'a str,
    pub(crate) fields: &'a Fields,
}

impl Session<'_> {
    pub(crate) fn title(&self) -> String {
        non_empty_or(written(self.fields.get("displayedTitle")), UNTITLED_SESSION)
    }

    fn key(&self, rest: &str) -> String {
        format!("{}/{rest}", self.id)
    }

    pub(crate) fn list(&self, key: &str) -> impl Iterator<Item = &Fields> {
        self.fields
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
    }

    /// The field of the session's derived state, empty when there is no such text.
    pub(crate) fn derived(&self, key: &str) -> &str {
        str_of(
            self.fields
                .get("derivedState")
                .and_then(|derived| derived.get(key)),
        )
    }

    /// The stop on an error that the session's derived state tells of.
    pub(crate) fn stop_on_error(&self) -> Option<StopOnError> {
        let is_stop = self.derived("state") == "your_turn" && self.derived("reason") == "error";
        is_stop.then(|| StopOnError {
            kind: ErrorKind::from_name(self.derived("errorKind")),
        })
    }

    /// The notice of the items that `concern` the user and that they handed nothing back on.
    fn notice_of_items<'a>(
        &'a self,
        kind: Kind,
        concern: impl Fn(&Item<&'a Fields>) -> bool,
    ) -> Option<Notice> {
        let mut found: Vec<(&str, Item<&Fields>, Waiting)> = self
            .list("items")
            .map(|fields| (str_of(fields.get("id")), Item::new(fields)))
            .filter(|(id, item)| concern(item) && !matches!(item.handed_back(id), Ok(true)))
            .map(|(id, item)| {
                let waiting = Waiting::of(&item);
                (id, item, waiting)
            })
            .collect();
        found.sort_by(|(a_id, a, a_waiting), (b_id, b, b_waiting)| {
            order_of(a)
                .partial_cmp(&order_of(b))
                .unwrap_or(Ordering::Equal)
                .then_with(|| a_waiting.compare(b_waiting))
                .then_with(|| compare_ids(a_id, b_id))
        });
        let entries: Vec<Entry> = found
            .into_iter()
            .map(|(id, item, waiting)| Entry {
                key: self.key(id),
                id: id.to_owned(),
                text: non_empty_or(written(item.get("title")), UNTITLED_ITEM),
                waiting: Some(waiting),
            })
            .collect();
        (!entries.is_empty()).then(|| Notice::new(self, kind, entries))
    }

    /// The key of the block itself is known together with those of its mirrored items, so a block
    /// whose items the server forgot in a restart is not new.
    fn blocked_notice(&self) -> Option<Notice> {
        let since = self.derived("since");
        if self.derived("state") != "blocked" || since.is_empty() {
            return None;
        }
        let key = self.key(&format!("blocked/{since}"));
        let entries: Vec<Entry> = self
            .list("mirroredItems")
            .filter_map(|item| self.mirrored_entry(item))
            .collect();
        if entries.is_empty() {
            let block = Entry {
                key,
                id: since.to_owned(),
                text: BLOCKED_TEXT.to_owned(),
                waiting: None,
            };
            return Some(Notice::new(self, Kind::Blocked, vec![block]));
        }
        let mut notice = Notice::new(self, Kind::Blocked, entries);
        notice.keys.insert(0, key);
        Some(notice)
    }

    /// The entry of a mirrored item that is open, `None` for one that ended or is none.
    pub(crate) fn mirrored_entry(&self, item: &Fields) -> Option<Entry> {
        let id = str_of(item.get("id"));
        let kind = DialogKind::deserialize(item.get("kind")?).ok()?;
        if id.is_empty() || item.get("ended").is_some_and(|ended| !ended.is_null()) {
            return None;
        }
        Some(Entry {
            key: self.key(id),
            id: id.to_owned(),
            text: non_empty_or(one_line(&waits_for(item, kind)), BLOCKED_TEXT),
            waiting: None,
        })
    }

    fn error_notice(&self) -> Option<Notice> {
        self.notice_of_state(Kind::Error, self.stop_on_error()?.text())
    }

    fn turn_notice(&self) -> Option<Notice> {
        if self.derived("state") != "your_turn" || self.derived("reason") != "finished" {
            return None;
        }
        self.notice_of_state(Kind::Turn, TURN_ENDED_TEXT.to_owned())
    }

    /// The notice that the session came into its derived state, known by the time it did. `None`
    /// when that time is not given.
    fn notice_of_state(&self, kind: Kind, text: String) -> Option<Notice> {
        let since = self.derived("since");
        if since.is_empty() {
            return None;
        }
        let entry = Entry {
            key: self.key(&format!("{}/{since}", kind.as_str())),
            id: since.to_owned(),
            text,
            waiting: None,
        };
        Some(Notice::new(self, kind, vec![entry]))
    }

    /// Known by the time of the pause, so that there is one in each pause.
    fn working_again_notice(&self, control: &PausedAndSilenced) -> Option<Notice> {
        let pause = control.pause.as_ref().filter(|_| control.is_notice_due())?;
        let asked_at = time::format_millis(pause.asked_at);
        let work = Entry {
            key: self.key(&format!("workingAgain/{asked_at}")),
            id: asked_at,
            text: WORKING_AGAIN_TEXT.to_owned(),
            waiting: None,
        };
        Some(Notice::new(self, Kind::WorkingAgain, vec![work]))
    }
}

/// What the open mirrored item of `kind` says it waits for: of a question dialog, its first
/// question.
fn waits_for(item: &Fields, kind: DialogKind) -> String {
    match kind {
        DialogKind::Question => item
            .get("questions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|asked| str_of(asked.get("question")))
            .find(|question| !question.is_empty())
            .unwrap_or("A question waits in the terminal")
            .to_owned(),
        DialogKind::Plan => "A plan waits for approval".to_owned(),
        DialogKind::Permission => {
            let tool = non_empty_or(str_of(item.get("tool")).to_owned(), "A tool");
            match str_of(item.get("description")) {
                "" => format!("{tool} wants to run"),
                description => format!("{tool} wants to run: {description}"),
            }
        }
    }
}

pub(crate) fn str_of(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

/// A title as the page writes it, which writes a number or a flag out too.
fn written(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.as_f64().map_or_default(|number| number.to_string()),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn non_empty_or(text: String, fallback: &str) -> String {
    if text.is_empty() {
        fallback.to_owned()
    } else {
        text
    }
}

/// `text` with every run of what JavaScript takes for white space made one space, and none at its
/// ends.
fn one_line(text: &str) -> String {
    let is_space = |character: char| {
        character == '\u{feff}' || (character.is_whitespace() && character != '\u{85}')
    };
    text.split(is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The place an item was given among the items, 0 for one that was given none.
fn order_of(item: &Item<&Fields>) -> f64 {
    match item.get("order") {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    }
    .filter(|order: &f64| order.is_finite())
    .unwrap_or_default()
}

/// Orders item ids as the page does, which compares them as words of a language, not by their
/// bytes: `_`, `-` and `.` come before digits and digits before letters, and the case of a letter
/// tells apart only ids that are otherwise the same, the small one first.
fn compare_ids(a: &str, b: &str) -> Ordering {
    fn rank(character: char) -> (u8, char) {
        match character {
            '_' => (0, '\0'),
            '-' => (1, '\0'),
            '.' => (2, '\0'),
            digit if digit.is_ascii_digit() => (3, digit),
            letter if letter.is_ascii_alphabetic() => (4, letter.to_ascii_lowercase()),
            other => (5, other),
        }
    }
    a.chars().map(rank).cmp(b.chars().map(rank)).then_with(|| {
        a.chars()
            .map(|character| character.is_ascii_uppercase())
            .cmp(b.chars().map(|character| character.is_ascii_uppercase()))
    })
}
