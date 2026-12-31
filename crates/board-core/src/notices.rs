//! Which notices a session of the board, and its deployments, may notify of, and what each says.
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
const STOPPED_TEXT: &str = "Stopped on an error";
const WORKING_AGAIN_TEXT: &str = "Paused, but working again";
/// What the board calls a session it shows no title for.
pub const UNTITLED_SESSION: &str = "Untitled session";
const UNTITLED_ITEM: &str = "Untitled item";
/// What stands for a session id in a notice of the deployments: the word their place has in the
/// page's address, which no session id is.
pub const DEPLOYS: &str = "deploys";
const DEPLOYS_TITLE: &str = "Deploys";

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
    /// Something among the deployments that waits for the owner.
    Deploy,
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
            Self::Deploy => "deploy",
        }
    }
}

/// What an entry of a notice is of, which the heading of its notification says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Subject {
    Decision,
    Action,
    Report,
    Question,
    Plan,
    Permission,
    /// A block that the board knows no dialog of.
    Block,
    Error,
    Turn,
    WorkingAgain,
    DeployHeld,
    DeployFailed,
    DeployAsks,
    DeployNeedsHub,
    /// A deployment that needs a hub to be merged.
    DeployReadyNeedsHub,
    DeployGateNeedsHub,
    DeployFailureNeedsHub,
    DeployNoteUnread,
    HubToAccept,
}

impl Subject {
    fn of_item(item: &Item<&Fields>) -> Self {
        match item.kind() {
            Some("decision") => Self::Decision,
            Some("action") => Self::Action,
            _ => Self::Report,
        }
    }

    const fn of_dialog(kind: DialogKind) -> Self {
        match kind {
            DialogKind::Question => Self::Question,
            DialogKind::Plan => Self::Plan,
            DialogKind::Permission => Self::Permission,
        }
    }

    /// What a call of the deployments is of, `None` for a kind that is not known here. `needs`
    /// is what a call for a missing hub says the hub is needed for, empty where it says nothing.
    fn of_call(kind: &str, needs: &str) -> Option<Self> {
        Some(match kind {
            "held" => Self::DeployHeld,
            "failed" => Self::DeployFailed,
            "asks" => Self::DeployAsks,
            "needs_hub" => Self::of_missing_hub(needs),
            "note_unread" => Self::DeployNoteUnread,
            "accept" => Self::HubToAccept,
            _ => return None,
        })
    }

    fn of_missing_hub(needs: &str) -> Self {
        match needs {
            "ready_to_merge" => Self::DeployReadyNeedsHub,
            "gate" => Self::DeployGateNeedsHub,
            "failed" => Self::DeployFailureNeedsHub,
            _ => Self::DeployNeedsHub,
        }
    }

    const fn heading(self) -> &'static str {
        match self {
            Self::Decision => "Decision to make",
            Self::Action => "Action to take",
            Self::Report => "Report to read",
            Self::Question => "Question to answer",
            Self::Plan => "Plan to approve",
            Self::Permission => "Permission to give",
            Self::Block => BLOCKED_TEXT,
            Self::Error => STOPPED_TEXT,
            Self::Turn => "Turn ended",
            Self::WorkingAgain => WORKING_AGAIN_TEXT,
            Self::DeployHeld => "Deploy waits for your signal",
            Self::DeployFailed => "Deploy failed",
            Self::DeployAsks => "Deploy needs you",
            Self::DeployNeedsHub => "Deploy needs a hub",
            Self::DeployReadyNeedsHub => "Needs a hub: ready to merge",
            Self::DeployGateNeedsHub => "Needs a hub: a gate waits",
            Self::DeployFailureNeedsHub => "Needs a hub: a run failed",
            Self::DeployNoteUnread => "This hub does not read notes",
            Self::HubToAccept => "A session says it is the deploy hub",
        }
    }
}

/// One thing that can make a notice new.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub key: String,
    pub id: String,
    pub of: Subject,
    /// What a notification says of it after the session's title, `None` when the title says enough.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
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

/// What one session may notify of in one kind, or one call of the deployments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// The session's, or [`DEPLOYS`].
    pub sid: String,
    /// The session's, or what names the deployment.
    pub title: String,
    pub kind: Kind,
    /// All the keys the notice is known by: those of its entries, and before them any other.
    pub keys: Vec<String>,
    pub entries: Vec<Entry>,
}

/// What a notification of a notice shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// What the notification is for.
    pub heading: String,
    /// The notice's title, with the detail where there is one.
    pub body: String,
    /// Lets a notification replace an earlier one of the same things.
    pub tag: String,
    pub sid: String,
    /// The view a click opens, `None` for the one remembered for the session.
    pub view: Option<&'static str>,
    /// The item a click opens: of several, the one that has waited longest. For a notice of the
    /// deployments it is the queue entry, `None` for the place itself.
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
            // By its key, so that a deployment that is held anew does not replace the notification
            // of its last hold without a sound.
            Kind::Deploy => format!("agent-board {} {}", self.sid, self.keys.join(",")),
        };
        Shown {
            heading: self.heading(),
            body: self.body(),
            tag,
            sid: self.sid.clone(),
            view: (self.kind == Kind::Blocked).then_some("control"),
            item: self.opened_item().map(str::to_owned),
        }
    }

    fn opened_item(&self) -> Option<&str> {
        if self.kind == Kind::Deploy {
            return self
                .entries
                .first()
                .map(|entry| entry.id.as_str())
                .filter(|id| !id.is_empty());
        }
        self.longest_waiting()
    }

    /// Whether the notification counts the entries instead of saying one of them. Several dialogs
    /// are not counted: of those the last is said.
    fn counts_entries(&self) -> bool {
        matches!(self.kind, Kind::Items | Kind::Reports) && self.entries.len() > 1
    }

    fn heading(&self) -> String {
        if !self.counts_entries() {
            return self
                .entries
                .last()
                .map_or_default(|entry| entry.of.heading().to_owned());
        }
        let count = self.entries.len();
        let all_are = |subject| self.entries.iter().all(|entry| entry.of == subject);
        if self.kind == Kind::Reports {
            format!("{count} reports to read")
        } else if all_are(Subject::Decision) {
            format!("{count} decisions to make")
        } else if all_are(Subject::Action) {
            format!("{count} actions to take")
        } else {
            format!("{count} items need you")
        }
    }

    fn body(&self) -> String {
        self.entries
            .last()
            .filter(|_| !self.counts_entries())
            .and_then(|entry| entry.detail.as_deref())
            .map_or_else(
                || self.title.clone(),
                |detail| format!("{}: {detail}", self.title),
            )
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
    fn clause(self) -> Option<&'static str> {
        self.kind.and_then(ErrorKind::clause)
    }

    pub(crate) fn text(self) -> String {
        self.clause().map_or_else(
            || STOPPED_TEXT.to_owned(),
            |clause| format!("{STOPPED_TEXT}: {clause}"),
        )
    }
}

/// The notices of what the owner is called for among the deployments, one for each call of the
/// payload's `deploys`. They are of no session, so none that is silenced takes them away. A call of
/// a kind that is not known here has none.
#[must_use]
pub fn notices_of_deploys(deploys: &Value) -> Vec<Notice> {
    deploys
        .get("calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(notice_of_call)
        .collect()
}

fn notice_of_call(call: &Value) -> Option<Notice> {
    let key = str_of(call.get("key"));
    if key.is_empty() {
        return None;
    }
    let of = Subject::of_call(str_of(call.get("kind")), str_of(call.get("needs")))?;
    Some(Notice {
        sid: DEPLOYS.to_owned(),
        title: non_empty_or(deployment_of(call), DEPLOYS_TITLE),
        kind: Kind::Deploy,
        keys: vec![key.to_owned()],
        entries: vec![Entry {
            key: key.to_owned(),
            id: str_of(call.get("id")).to_owned(),
            of,
            detail: None,
            waiting: None,
        }],
    })
}

/// The repository and number of the deployment a call is about, empty for a call about none.
fn deployment_of(call: &Value) -> String {
    let repo = str_of(call.get("repo"));
    match call.get("number").and_then(Value::as_u64) {
        Some(number) => format!("{repo} #{number}"),
        None => repo.to_owned(),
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
                of: Subject::of_item(&item),
                detail: Some(non_empty_or(written(item.get("title")), UNTITLED_ITEM)),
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
                of: Subject::Block,
                detail: None,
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
            of: Subject::of_dialog(kind),
            detail: asked(item, kind)
                .map(|asked| one_line(&asked))
                .filter(|line| !line.is_empty()),
            waiting: None,
        })
    }

    fn error_notice(&self) -> Option<Notice> {
        let clause = self.stop_on_error()?.clause().map(str::to_owned);
        self.notice_of_state(Kind::Error, Subject::Error, clause)
    }

    fn turn_notice(&self) -> Option<Notice> {
        if self.derived("state") != "your_turn" || self.derived("reason") != "finished" {
            return None;
        }
        self.notice_of_state(Kind::Turn, Subject::Turn, None)
    }

    /// The notice that the session came into its derived state, known by the time it did. `None`
    /// when that time is not given.
    fn notice_of_state(&self, kind: Kind, of: Subject, detail: Option<String>) -> Option<Notice> {
        let since = self.derived("since");
        if since.is_empty() {
            return None;
        }
        let entry = Entry {
            key: self.key(&format!("{}/{since}", kind.as_str())),
            id: since.to_owned(),
            of,
            detail,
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
            of: Subject::WorkingAgain,
            detail: None,
            waiting: None,
        };
        Some(Notice::new(self, Kind::WorkingAgain, vec![work]))
    }
}

/// What a notification says is asked for by the open mirrored item of `kind`: of a question
/// dialog its first question, of a permission dialog the tool and what it would run.
fn asked(item: &Fields, kind: DialogKind) -> Option<String> {
    match kind {
        DialogKind::Question => item
            .get("questions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|asked| str_of(asked.get("question")))
            .find(|question| !question.is_empty())
            .map(str::to_owned),
        DialogKind::Plan => None,
        DialogKind::Permission => {
            let tool = non_empty_or(str_of(item.get("tool")).to_owned(), "A tool");
            Some(match str_of(item.get("description")) {
                "" => format!("{tool} wants to run"),
                description => format!("{tool} wants to run: {description}"),
            })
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
