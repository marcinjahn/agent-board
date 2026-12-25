//! Which notices a session of the board may notify of, and what each says.
//!
//! The page raises browser notifications by the same rules, in `notification-rules.js`; the cases
//! in `tests/page/fixtures/notices/` hold both to them. A session is taken as the JSON the board's
//! payload has for it, and as in the page no field is taken to be well formed. No text here comes
//! from the session's excerpt, its directory or anything else its terminal shows, but the one line
//! that says what a dialog waits for.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::{Fields, Item};
use crate::derived_state::DialogKind;
use crate::json::is_truthy;

const BLOCKED_TEXT: &str = "Blocked in the terminal";
const TURN_ENDED_TEXT: &str = "Its turn ended";
const TURN_FAILED_TEXT: &str = "Its turn stopped on an error";
const UNTITLED_SESSION: &str = "Untitled session";
const UNTITLED_ITEM: &str = "Untitled item";

/// What a notice is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Items that need the user.
    Items,
    /// A dialog that blocks the session in its terminal.
    Blocked,
    /// A turn that ended.
    Turn,
}

impl Kind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Items => "items",
            Self::Blocked => "blocked",
            Self::Turn => "turn",
        }
    }
}

/// One thing that can make a notice new.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub key: String,
    pub id: String,
    pub text: String,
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
            Kind::Blocked | Kind::Turn => {
                format!("agent-board {} {} {ids}", self.sid, self.kind.as_str())
            }
        };
        let body = if self.kind == Kind::Items && self.entries.len() > 1 {
            format!("{} items need you", self.entries.len())
        } else {
            self.entries
                .last()
                .map(|entry| entry.text.clone())
                .unwrap_or_default()
        };
        Shown {
            title: self.title.clone(),
            body,
            tag,
            sid: self.sid.clone(),
            view: (self.kind == Kind::Blocked).then_some("control"),
        }
    }
}

/// The notices of one session of the board's payload: of its items, its block and its ended turn,
/// in that order. A session that is archived or not live has none.
#[must_use]
pub fn notices(session: &Value) -> Vec<Notice> {
    let Some(fields) = session.as_object() else {
        return Vec::new();
    };
    let is_set = |key: &str| fields.get(key).is_some_and(is_truthy);
    if is_set("archived") || !is_set("live") {
        return Vec::new();
    }
    let session = Session {
        id: str_of(fields.get("id")),
        fields,
    };
    [
        session.items_notice(),
        session.blocked_notice(),
        session.turn_notice(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A session of the payload that is on the board.
struct Session<'a> {
    id: &'a str,
    fields: &'a Fields,
}

impl Session<'_> {
    fn title(&self) -> String {
        non_empty_or(written(self.fields.get("displayedTitle")), UNTITLED_SESSION)
    }

    fn key(&self, rest: &str) -> String {
        format!("{}/{rest}", self.id)
    }

    fn list(&self, key: &str) -> impl Iterator<Item = &Fields> {
        self.fields
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
    }

    /// The field of the session's derived state, empty when there is no such text.
    fn derived(&self, key: &str) -> &str {
        str_of(
            self.fields
                .get("derivedState")
                .and_then(|derived| derived.get(key)),
        )
    }

    fn items_notice(&self) -> Option<Notice> {
        let mut needing: Vec<(&str, Item<&Fields>)> = self
            .list("items")
            .map(|fields| (str_of(fields.get("id")), Item::new(fields)))
            .filter(|(id, item)| item.awaits_user() && !matches!(item.handed_back(id), Ok(true)))
            .collect();
        needing.sort_by(|(a_id, a), (b_id, b)| {
            order_of(a)
                .partial_cmp(&order_of(b))
                .unwrap_or(Ordering::Equal)
                .then_with(|| compare_ids(a_id, b_id))
        });
        let entries: Vec<Entry> = needing
            .into_iter()
            .map(|(id, item)| Entry {
                key: self.key(id),
                id: id.to_owned(),
                text: non_empty_or(written(item.get("title")), UNTITLED_ITEM),
            })
            .collect();
        (!entries.is_empty()).then(|| Notice::new(self, Kind::Items, entries))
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
            };
            return Some(Notice::new(self, Kind::Blocked, vec![block]));
        }
        let mut notice = Notice::new(self, Kind::Blocked, entries);
        notice.keys.insert(0, key);
        Some(notice)
    }

    /// The entry of a mirrored item that is open, `None` for one that ended or is none.
    fn mirrored_entry(&self, item: &Fields) -> Option<Entry> {
        let id = str_of(item.get("id"));
        let kind = DialogKind::deserialize(item.get("kind")?).ok()?;
        if id.is_empty() || item.get("ended").is_some_and(|ended| !ended.is_null()) {
            return None;
        }
        Some(Entry {
            key: self.key(id),
            id: id.to_owned(),
            text: non_empty_or(one_line(&waits_for(item, kind)), BLOCKED_TEXT),
        })
    }

    fn turn_notice(&self) -> Option<Notice> {
        let since = self.derived("since");
        if self.derived("state") != "your_turn" || since.is_empty() {
            return None;
        }
        let text = match self.derived("reason") {
            "finished" => TURN_ENDED_TEXT,
            "error" => TURN_FAILED_TEXT,
            _ => return None,
        };
        let turn = Entry {
            key: self.key(&format!("turn/{since}")),
            id: since.to_owned(),
            text: text.to_owned(),
        };
        Some(Notice::new(self, Kind::Turn, vec![turn]))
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

fn str_of(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

/// A title as the page writes it, which writes a number or a flag out too.
fn written(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number
            .as_f64()
            .map(|number| number.to_string())
            .unwrap_or_default(),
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
    a.chars()
        .map(rank)
        .cmp(b.chars().map(rank))
        .then_with(|| {
            a.chars()
                .map(|character| character.is_ascii_uppercase())
                .cmp(b.chars().map(|character| character.is_ascii_uppercase()))
        })
}
