//! The waiting summary: which sessions are on the board, what each has waiting for the user, and
//! how many things wait in all.
//!
//! The page's sessions list is the original of this rule, in `session-groups.ts` and
//! `session-state.ts`; the cases in `web/tests/fixtures/waiting-summary.json` hold both to the same
//! count, groups, order and words. A session is taken as the JSON the board's payload has for it,
//! and as in the page no field is taken to be well formed.

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use serde_json::Value;

use crate::board::{Fields, Item};
use crate::json::is_truthy;
use crate::notices::{BLOCKED_TEXT, Session, StopOnError, str_of};
use crate::paused_and_silenced::{self, PausedAndSilenced};
use crate::time;
use crate::typed_delivery::TypedState;

/// The version of the summary's form. A later one may add to it, and takes nothing away.
const VERSION: u32 = 1;

const WAITING: &str = "waiting";
const RUNNING: &str = paused_and_silenced::GROUP_PLACE.0;
const ENDED: &str = paused_and_silenced::GROUP_PLACE.1;

/// The key and the title of each group, in the order of the list. The ended sessions are in none.
const GROUPS: [(&str, &str); 3] = [
    (WAITING, "Waiting for you"),
    (RUNNING, "Running"),
    (paused_and_silenced::GROUP, paused_and_silenced::GROUP_TITLE),
];

/// A working session of which nothing was heard for longer than this is no longer said to work.
const QUIET_AFTER: SignedDuration = SignedDuration::from_mins(30);

const SEPARATOR: &str = " · ";

const UNREADABLE_TITLE: &str = "Unreadable board";
const UNREADABLE_TEXT: &str = "This board could not be read";
const NOT_DELIVERED_TEXT: &str = "Could not deliver.";
const NOT_CONFIRMED_TEXT: &str = "Sent, not confirmed.";
const NOT_ENDED_TEXT: &str = "Could not be ended";

/// What waits for the user on the whole board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingSummary {
    version: u32,
    /// The counts of all sessions but the silenced ones.
    total: u64,
    /// The groups that have a session.
    groups: Vec<Group>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Group {
    key: &'static str,
    title: &'static str,
    sessions: Vec<ListedSession>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ListedSession {
    id: String,
    title: String,
    state: String,
    count: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    silenced: bool,
}

impl WaitingSummary {
    /// The summary at the time `now` of the sessions of the board's payload, those whose board
    /// cannot be read among them.
    #[must_use]
    pub fn of(sessions: &[Value], now: Timestamp) -> Self {
        let (unreadable, mut readable): (Vec<&Fields>, Vec<&Fields>) = sessions
            .iter()
            .filter_map(Value::as_object)
            .partition(|fields| is_unreadable(fields));
        readable.sort_by(|a, b| str_of(b.get("updatedAt")).cmp(str_of(a.get("updatedAt"))));

        let rows: Vec<(&'static str, ListedSession)> = readable
            .into_iter()
            .filter_map(|fields| row(fields, now))
            .chain(unreadable.into_iter().filter_map(unreadable_row))
            .collect();
        Self {
            version: VERSION,
            total: rows
                .iter()
                .filter(|(_, session)| !session.silenced)
                .map(|(_, session)| session.count)
                .sum(),
            groups: GROUPS
                .into_iter()
                .filter_map(|(key, title)| {
                    let sessions: Vec<ListedSession> = rows
                        .iter()
                        .filter(|(group, _)| *group == key)
                        .map(|(_, session)| session.clone())
                        .collect();
                    (!sessions.is_empty()).then_some(Group {
                        key,
                        title,
                        sessions,
                    })
                })
                .collect(),
        }
    }
}

/// Whether the payload gives the reason why the board cannot be read in place of its session.
fn is_unreadable(fields: &Fields) -> bool {
    fields.contains_key("error") && !fields.contains_key("items")
}

fn unreadable_row(fields: &Fields) -> Option<(&'static str, ListedSession)> {
    fields.get("live").is_some_and(is_truthy).then(|| {
        let session = ListedSession {
            id: str_of(fields.get("id")).to_owned(),
            title: UNREADABLE_TITLE.to_owned(),
            state: UNREADABLE_TEXT.to_owned(),
            count: 0,
            silenced: false,
        };
        (WAITING, session)
    })
}

/// The session as it is listed, with the key of its group. `None` for one that is not listed: an
/// archived one, and one that is not live and has no pause.
fn row(fields: &Fields, now: Timestamp) -> Option<(&'static str, ListedSession)> {
    let is_set = |key: &str| fields.get(key).is_some_and(is_truthy);
    if is_set("archived") {
        return None;
    }
    let session = Session {
        id: str_of(fields.get("id")),
        fields,
    };
    let control = PausedAndSilenced::of(fields);
    let is_live = is_set("live");
    let waiting = Waiting::of(&session);
    let state = if is_live {
        State::of(&session, waiting.items, now)
    } else {
        State::Ended
    };
    let ordinary = if state == State::Ended {
        ENDED
    } else if waiting.needing() > 0 || state.waits_for_user() {
        WAITING
    } else {
        RUNNING
    };
    let replacing = control.group(ordinary);
    let group = replacing.unwrap_or(ordinary);
    if group == ENDED {
        return None;
    }

    let to_read = control.count(waiting.to_read);
    let count = control.count(waiting.needing() + waiting.to_read);
    let trouble = if is_live { trouble_of(&session) } else { None };
    let words = trouble.map_or_else(
        || {
            let waits_by_state = replacing.is_none() && state.waits_for_user();
            words_of(count, to_read, state, &control, waits_by_state)
        },
        str::to_owned,
    );
    let listed = ListedSession {
        id: session.id.to_owned(),
        title: session.title(),
        state: words,
        count,
        silenced: control.is_silenced,
    };
    Some((group, listed))
}

/// How many things of each sort a session has for the user.
struct Waiting {
    /// The open decisions and actions.
    items: u64,
    dialogs: u64,
    /// 1 when the last turn stopped on an error, which leaves the user to say how to go on.
    stops: u64,
    /// The unread reports.
    to_read: u64,
}

impl Waiting {
    fn of<'a>(session: &'a Session<'_>) -> Self {
        let left_open = |concern: fn(&Item<&'a Fields>) -> bool| {
            tally(session.list("items").filter(|fields| {
                let item = Item::new(*fields);
                concern(&item) && !matches!(item.handed_back(str_of(item.get("id"))), Ok(true))
            }))
        };
        Self {
            items: left_open(Item::awaits_user),
            dialogs: tally(
                session
                    .list("mirroredItems")
                    .filter_map(|item| session.mirrored_entry(item)),
            ),
            stops: u64::from(session.stop_on_error().is_some()),
            to_read: left_open(Item::is_unread_report),
        }
    }

    /// Reports ask nothing of the user, so they are not among what needs them.
    const fn needing(&self) -> u64 {
        self.items + self.dialogs + self.stops
    }
}

fn tally(things: impl Iterator) -> u64 {
    things.map(|_| 1).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ended,
    Ending,
    Blocked,
    Quiet,
    Working,
    Error(StopOnError),
    Waiting,
    Finished,
    YourTurn,
    /// Nothing is known of what the session does.
    Idle,
}

impl State {
    /// The first state that applies to the live `session`, which has `items` open decisions and
    /// actions.
    fn of(session: &Session<'_>, items: u64, now: Timestamp) -> Self {
        // A session that ended and is live nevertheless is still going down.
        if matches!(ending_of(session), "ending" | "ended") {
            return Self::Ending;
        }
        if let Some(stop) = session.stop_on_error() {
            return Self::Error(stop);
        }
        match session.derived("state") {
            "blocked" => Self::Blocked,
            "working" if is_quiet(session, now) => Self::Quiet,
            "working" => Self::Working,
            "your_turn" if items > 0 => Self::Waiting,
            "your_turn" if !str_of(session.fields.get("finishedAt")).is_empty() => Self::Finished,
            "your_turn" => Self::YourTurn,
            _ => Self::Idle,
        }
    }

    fn text(self) -> String {
        match self {
            Self::Ended => "Ended",
            Self::Ending => "Ending…",
            Self::Blocked => BLOCKED_TEXT,
            Self::Quiet => "No word",
            Self::Working => "Working",
            Self::Error(stop) => return stop.text(),
            Self::Waiting => "waiting",
            Self::Finished => "Finished",
            Self::YourTurn => "Your turn",
            Self::Idle => "Idle",
        }
        .to_owned()
    }

    /// Whether the state itself is that the session goes on only when the user does something.
    const fn waits_for_user(self) -> bool {
        matches!(self, Self::Waiting | Self::Blocked | Self::Error(_))
    }

    /// Whether the words of a count that has something that needs the user leave this state to be
    /// said.
    const fn is_said_beside_count(self) -> bool {
        !matches!(self, Self::Ended | Self::YourTurn | Self::Idle)
    }
}

fn ending_of<'a>(session: &'a Session<'_>) -> &'a str {
    str_of(
        session
            .fields
            .get("ending")
            .and_then(|ending| ending.get("state")),
    )
}

/// Whether nothing was heard of the session for too long. One without a time that can be read is
/// not quiet.
fn is_quiet(session: &Session<'_>, now: Timestamp) -> bool {
    let now_shown = session.fields.get("derivedNow");
    [
        str_of(session.fields.get("updatedAt")),
        session.derived("since"),
        str_of(now_shown.and_then(|shown| shown.get("at"))),
    ]
    .into_iter()
    .filter_map(|text| time::parse(text).ok())
    .max()
    .is_some_and(|heard_at| now.duration_since(heard_at) > QUIET_AFTER)
}

/// What went wrong with the live session, which is said in place of everything else.
fn trouble_of(session: &Session<'_>) -> Option<&'static str> {
    let has_delivery = |typed: TypedState| {
        session.list("items").any(|fields| {
            let item = Item::new(fields);
            matches!(item.held_input(str_of(item.get("id"))), Ok(Some(_)))
                && item.get("pending").is_some_and(is_truthy)
                && str_of(item.get("typed")) == typed.as_str()
        })
    };
    if has_delivery(TypedState::Failed) {
        Some(NOT_DELIVERED_TEXT)
    } else if has_delivery(TypedState::Unconfirmed) {
        Some(NOT_CONFIRMED_TEXT)
    } else {
        (ending_of(session) == "failed").then_some(NOT_ENDED_TEXT)
    }
}

/// What waits and the state. The words of a pause or a resumed start stand in place of the state,
/// but a session that waits for the user by its state alone still says that state first, and one
/// that stopped on an error says so whatever else waits.
fn words_of(
    count: u64,
    to_read: u64,
    state: State,
    control: &PausedAndSilenced,
    waits_by_state: bool,
) -> String {
    let needs_nothing = count == to_read;
    let mut words = Vec::new();
    if count > 0 {
        words.push(waiting_words(count - to_read, to_read));
    }
    let control_words = control.words();
    let says_state = if control_words.is_some() {
        waits_by_state && (needs_nothing || matches!(state, State::Error(_)))
    } else {
        needs_nothing || state.is_said_beside_count()
    };
    if says_state {
        words.push(state.text());
    }
    if let Some(control_words) = control_words {
        words.push(control_words.into_owned());
        words.extend(
            control
                .background_running()
                .filter(|running| *running > 0)
                .map(background_words),
        );
    }
    words.join(SEPARATOR)
}

fn waiting_words(needing: u64, to_read: u64) -> String {
    let needing = match needing {
        0 => None,
        1 => Some("1 needs you".to_owned()),
        _ => Some(format!("{needing} need you")),
    };
    let to_read = (to_read > 0).then(|| format!("{to_read} to read"));
    needing
        .into_iter()
        .chain(to_read)
        .collect::<Vec<_>>()
        .join(", ")
}

fn background_words(running: u64) -> String {
    if running == 1 {
        "1 background task still runs".to_owned()
    } else {
        format!("{running} background tasks still run")
    }
}
