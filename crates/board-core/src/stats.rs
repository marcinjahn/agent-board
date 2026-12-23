//! What the event log says about how the user's input reached the sessions: the reply of
//! `/api/stats`.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::delivery::Seen;
use crate::events::Event;
use crate::json::to_compact_text;
use crate::time::{self, InvalidTimestamp};

/// The entries of session events, which say nothing about the user's input and would only move
/// the time the figures start from.
const SESSION_EVENT: &str = "session_event";

/// The statistics of `events`, or of the events about `session` when one is given. An empty
/// `session` is no filter.
///
/// Events without a text `event` and `at` are not counted, nor are session events.
///
/// # Errors
///
/// Returns [`InvalidTimestamp`] when an event that a duration is measured from or to has an `at`
/// that is not a timestamp.
pub fn report(events: &[Event], session: Option<&str>) -> Result<Value, InvalidTimestamp> {
    let session = session.filter(|session| !session.is_empty());
    let entries: Vec<Entry> = events
        .iter()
        .filter_map(Entry::of)
        .filter(|entry| entry.name != SESSION_EVENT)
        .filter(|entry| session.is_none_or(|session| entry.text("session") == Some(session)))
        .collect();

    let mut deploy_requests = delivery_stats(&entries, "deploy_requested", "request")?;
    deploy_requests.insert(
        "outcomes".to_owned(),
        Value::Object(count(
            entries
                .iter()
                .filter(|entry| entry.name == "deploy_requested")
                .map(|entry| entry.get("outcome")),
        )),
    );

    Ok(json!({
        "since": entries.first().map(|entry| entry.at),
        "handBacks": delivery_stats(&entries, "handed_back", "hand_back")?,
        "deployRequests": deploy_requests,
        "watchers": watcher_stats(&entries),
    }))
}

/// An event that has the `event` and `at` every statistic reads.
struct Entry<'a> {
    name: &'a str,
    at: &'a str,
    event: &'a Event,
}

impl<'a> Entry<'a> {
    fn of(event: &'a Event) -> Option<Self> {
        Some(Self {
            name: event.get("event")?.as_str()?,
            at: event.get("at")?.as_str()?,
            event,
        })
    }

    fn get(&self, field: &str) -> Option<&'a Value> {
        self.event.get(field)
    }

    fn text(&self, field: &str) -> Option<&'a str> {
        self.get(field)?.as_str()
    }

    /// The `(session, item, ref)` the event is about.
    fn input(&self) -> InputKey {
        (
            identity(self.get("session")),
            identity(self.get("item")),
            identity(self.get("ref")),
        )
    }
}

type InputKey = (String, String, String);

/// A hashable stand-in for a JSON value, with a missing one as `null`.
fn identity(value: Option<&Value>) -> String {
    to_compact_text(value.unwrap_or(&Value::Null))
}

/// How many times each value occurs, in order of first occurrence, keyed the way `json.dumps`
/// keys a dictionary.
fn count<'a>(values: impl Iterator<Item = Option<&'a Value>>) -> Map<String, Value> {
    let mut counts = Map::new();
    for value in values {
        let key = match value {
            Some(Value::String(text)) => text.clone(),
            other => identity(other),
        };
        let seen = counts.get(&key).and_then(Value::as_u64).unwrap_or(0);
        counts.insert(key, (seen + 1).into());
    }
    counts
}

fn seconds_between(start: &str, end: &str) -> Result<f64, InvalidTimestamp> {
    let microseconds = time::parse(end)?.as_microsecond() - time::parse(start)?.as_microsecond();
    #[expect(
        clippy::cast_precision_loss,
        reason = "a span of microseconds stays far below 2^53"
    )]
    Ok(microseconds as f64 / 1e6)
}

fn distribution(mut values: Vec<f64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_by(f64::total_cmp);
    let percentile = |share: f64| {
        // Python's `round`, which takes a tie to the even neighbour.
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the rank is between 0 and the number of values"
        )]
        let rank = (share * values.len() as f64).round_ties_even() as usize;
        values[rank.saturating_sub(1)]
    };
    json!({"p50": percentile(0.5), "p90": percentile(0.9), "max": values[values.len() - 1]})
}

/// How long the user's input of one kind took from reaching the server to reaching a watcher, and
/// from there to being confirmed by the session. Input that was typed into the session instead is
/// counted under `typed`, which is there only when there is any.
fn delivery_stats(
    entries: &[Entry],
    origin: &str,
    input_kind: &str,
) -> Result<Map<String, Value>, InvalidTimestamp> {
    // Hash maps: every figure below is a count or a distribution, so order is of no consequence.
    let mut arrived: HashMap<InputKey, &str> = HashMap::new();
    let mut deliveries: HashMap<InputKey, Vec<&str>> = HashMap::new();
    let mut confirmed: HashMap<InputKey, &str> = HashMap::new();
    let mut typed: HashSet<InputKey> = HashSet::new();
    for entry in entries {
        if entry.name == origin
            && entry
                .get("outcome")
                .is_none_or(|outcome| outcome == "queued")
        {
            arrived.entry(entry.input()).or_insert(entry.at);
        } else if entry.name == "delivered" && entry.text("input") == Some(input_kind) {
            deliveries.entry(entry.input()).or_default().push(entry.at);
        } else if entry.name == "confirmed" && entry.text("input") == Some(input_kind) {
            confirmed.entry(entry.input()).or_insert(entry.at);
            // Also input whose sending seemed to fail.
            if entry.text("seen") == Some(Seen::Typed.as_str()) {
                typed.insert(entry.input());
            }
        } else if entry.name == "typed_sent" {
            typed.insert(entry.input());
        } else if matches!(entry.name, "typed_failed" | "sent_again") {
            typed.remove(&entry.input());
        }
    }
    typed.retain(|key| arrived.contains_key(key) && !deliveries.contains_key(key));

    let first_delivery = |key: &InputKey| deliveries.get(key).and_then(|at| at.first().copied());
    let mut latencies = Vec::new();
    let mut confirmation_latencies = Vec::new();
    let mut delivered_more_than_once = 0;
    let mut unconfirmed = 0;
    for (key, arrived_at) in &arrived {
        let Some(delivered_at) = first_delivery(key) else {
            continue;
        };
        latencies.push(seconds_between(arrived_at, delivered_at)?);
        if deliveries[key].len() > 1 {
            delivered_more_than_once += 1;
        }
        match confirmed.get(key) {
            Some(confirmed_at) => {
                confirmation_latencies.push(seconds_between(delivered_at, confirmed_at)?);
            }
            // The session has yet to act, it never did, or the user gave new input on the item
            // first.
            None => unconfirmed += 1,
        }
    }

    let mut stats = Map::new();
    stats.insert("count".to_owned(), arrived.len().into());
    stats.insert("delivered".to_owned(), latencies.len().into());
    stats.insert(
        "notDelivered".to_owned(),
        (arrived.len() - latencies.len() - typed.len()).into(),
    );
    stats.insert(
        "deliveredMoreThanOnce".to_owned(),
        delivered_more_than_once.into(),
    );
    stats.insert("latencySeconds".to_owned(), distribution(latencies));
    stats.insert(
        "confirmed".to_owned(),
        arrived
            .keys()
            .filter(|key| confirmed.contains_key(*key))
            .count()
            .into(),
    );
    stats.insert("unconfirmed".to_owned(), unconfirmed.into());
    stats.insert(
        "confirmationLatencySeconds".to_owned(),
        distribution(confirmation_latencies),
    );
    if !typed.is_empty() {
        let confirmed = typed
            .iter()
            .filter(|key| confirmed.contains_key(*key))
            .count();
        stats.insert(
            "typed".to_owned(),
            json!({
                "count": typed.len(),
                "confirmed": confirmed,
                "unconfirmed": typed.len() - confirmed,
            }),
        );
    }
    Ok(stats)
}

fn watcher_stats(entries: &[Entry]) -> Value {
    let started: HashSet<String> = entries
        .iter()
        .filter(|entry| entry.name == "watcher_started")
        .map(|entry| identity(entry.get("watcher")))
        .collect();
    let ended: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.name == "watcher_ended")
        .collect();
    let ended_watchers: HashSet<String> = ended
        .iter()
        .map(|entry| identity(entry.get("watcher")))
        .collect();
    let details = |reason: &str| {
        count(
            ended
                .iter()
                .filter(|entry| entry.text("reason") == Some(reason))
                .map(|entry| entry.get("detail")),
        )
    };

    json!({
        "started": started.len(),
        "endReasons": count(ended.iter().map(|entry| entry.get("reason"))),
        "noEndRecorded": started.difference(&ended_watchers).count(),
        "errors": details("error"),
        "signals": details("signal"),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Written by the Python board's code for these events: a log of two sessions, with the same
    /// input delivered twice, a refused deploy request, watchers that end every way, and events
    /// the statistics ignore.
    const LOG: &str = r#"{"at": "2025-12-15T07:00:00.000Z", "event": "handed_back", "session": "s1", "item": 1, "ref": 1, "kind": "question"}
{"at": "2025-12-15T07:00:00.500Z", "event": "handed_back", "session": "s1", "item": 2, "ref": 2, "kind": "task"}
{"at": "2025-12-15T07:00:01.000Z", "event": "handed_back", "session": "s1", "item": 3, "ref": 3, "kind": "task"}
{"at": "2025-12-15T07:00:01.500Z", "event": "handed_back", "session": "s1", "item": 4, "ref": 4, "kind": "question", "by": "dev"}
{"at": "2025-12-15T07:00:02.000Z", "event": "handed_back", "session": "s1", "item": 5, "ref": 5, "kind": "task"}
{"at": "2025-12-15T07:00:02.500Z", "event": "handed_back", "session": "s2", "item": 1, "ref": 1, "kind": "task"}
{"at": "2025-12-15T07:00:01.500Z", "event": "delivered", "session": "s1", "item": 1, "ref": 1, "input": "hand_back", "watcher": "w1"}
{"at": "2025-12-15T07:00:00.750Z", "event": "delivered", "session": "s1", "item": 2, "ref": 2, "input": "hand_back", "watcher": "w1"}
{"at": "2025-12-15T07:00:10.750Z", "event": "delivered", "session": "s1", "item": 2, "ref": 2, "input": "hand_back", "watcher": "w2"}
{"at": "2025-12-15T07:00:15.750Z", "event": "delivered_again", "session": "s1", "item": 2, "ref": 2, "input": "hand_back", "watcher": "w2"}
{"at": "2025-12-15T07:00:02.500Z", "event": "delivered", "session": "s1", "item": 4, "ref": 4, "input": "hand_back", "watcher": "w1"}
{"at": "2025-12-15T07:00:05.125Z", "event": "delivered", "session": "s1", "item": 5, "ref": 5, "input": "hand_back", "watcher": "w2"}
{"at": "2025-12-15T07:00:04.500Z", "event": "delivered", "session": "s2", "item": 1, "ref": 1, "input": "hand_back", "watcher": "w3"}
{"at": "2025-12-15T07:00:05.750Z", "event": "confirmed", "session": "s1", "item": 1, "ref": 1, "input": "hand_back", "deliveries": 1, "seen": "watcher"}
{"at": "2025-12-15T07:00:01.750Z", "event": "confirmed", "session": "s1", "item": 2, "ref": 2, "input": "hand_back", "deliveries": 2, "seen": "page"}
{"at": "2025-12-15T07:01:00.000Z", "event": "confirmed", "session": "s1", "item": 4, "ref": 4, "input": "hand_back", "deliveries": 1, "seen": "watcher"}
{"at": "2025-12-15T07:00:09.000Z", "event": "delivered", "session": "s1", "item": 3, "ref": 3, "input": "request", "watcher": "w1"}
{"at": "2025-12-15T07:00:20.000Z", "event": "deploy_requested", "session": "s1", "item": 6, "ref": 7, "url": "https://github.com/a/b/pull/1", "outcome": "queued"}
{"at": "2025-12-15T07:00:21.000Z", "event": "deploy_requested", "session": "s2", "item": 2, "ref": 3, "url": "https://github.com/a/b/pull/2", "outcome": "queued"}
{"at": "2025-12-15T07:00:22.000Z", "event": "deploy_requested", "url": "https://example.com/x", "outcome": "refused", "status": 400, "error": "not a pull request"}
{"at": "2025-12-15T07:00:23.000Z", "event": "deploy_requested", "session": "s1", "item": 7, "ref": 8, "url": "https://github.com/a/b/pull/3", "outcome": "superseded"}
{"at": "2025-12-15T07:00:24.000Z", "event": "deploy_requested", "session": "s2", "item": 3, "ref": 4, "url": "https://github.com/a/b/pull/4"}
{"at": "2025-12-15T07:00:25.000Z", "event": "deploy_requested", "session": "s2", "item": 4, "ref": 5, "url": "https://github.com/a/b/pull/5", "outcome": null}
{"at": "2025-12-15T07:00:21.500Z", "event": "delivered", "session": "s1", "item": 6, "ref": 7, "input": "request", "watcher": "w1"}
{"at": "2025-12-15T07:00:25.250Z", "event": "delivered", "session": "s2", "item": 2, "ref": 3, "input": "request", "watcher": "w3"}
{"at": "2025-12-15T07:00:27.500Z", "event": "delivered", "session": "s2", "item": 3, "ref": 4, "input": "request", "watcher": "w3"}
{"at": "2025-12-15T07:00:40.000Z", "event": "confirmed", "session": "s1", "item": 6, "ref": 7, "input": "request", "deliveries": 1, "seen": "watcher"}
{"at": "2025-12-15T07:00:41.000Z", "event": "deploy_request_withdrawn", "session": "s2", "item": 2, "ref": 3}
{"at": "2025-12-15T07:00:50.000Z", "event": "reminded", "session": "s1", "item": 3, "ref": 3, "input": "hand_back"}
{"at": "2025-12-15T07:00:00.000Z", "event": "watcher_started", "session": "s1", "watcher": "w1", "pid": 100}
{"at": "2025-12-15T07:00:00.250Z", "event": "watcher_started", "session": "s1", "watcher": "w2", "pid": 101}
{"at": "2025-12-15T07:00:00.500Z", "event": "watcher_started", "session": "s2", "watcher": "w3", "pid": 102}
{"at": "2025-12-15T07:01:10.000Z", "event": "watcher_started", "session": "s2", "watcher": "w1", "pid": 103}
{"at": "2025-12-15T07:01:20.000Z", "event": "watcher_started", "session": "s2", "watcher": "w4", "pid": 104}
{"at": "2025-12-15T07:01:30.000Z", "event": "watcher_ended", "session": "s1", "watcher": "w1", "reason": "error", "detail": "boom"}
{"at": "2025-12-15T07:01:31.000Z", "event": "watcher_ended", "session": "s1", "watcher": "w2", "reason": "signal", "detail": "SIGTERM"}
{"at": "2025-12-15T07:01:32.000Z", "event": "watcher_ended", "session": "s2", "watcher": "w3", "reason": "error", "detail": "boom"}
{"at": "2025-12-15T07:01:33.000Z", "event": "watcher_ended", "session": "s2", "watcher": "w4", "reason": "error", "detail": "fork failed"}
{"at": "2025-12-15T07:01:34.000Z", "event": "watcher_ended", "session": "s2", "watcher": "w9", "reason": "input", "detail": null}
{"at": "2025-12-15T07:01:35.000Z", "event": "watcher_ended", "session": "s2", "watcher": "w9", "reason": "signal", "detail": "SIGINT"}
{"at": "2025-12-15T07:01:36.000Z", "event": "watcher_ended", "session": "s2", "watcher": "w9", "reason": "signal", "detail": "SIGTERM"}
{"at": "2025-12-15T07:01:37.000Z", "event": "watcher_ended", "session": "s2", "watcher": "w9"}
{"at": "2025-12-15T07:01:38.000Z", "event": "watcher_ended", "session": "s1", "watcher": "w1", "reason": "error"}
{"at": "2025-12-15T07:01:40.000Z", "event": 5, "session": "s1"}
{"event": "delivered", "session": "s1"}
{"at": 7, "event": "watcher_started", "watcher": "w8"}
"#;

    fn events() -> Vec<Event> {
        LOG.lines()
            .map(|line| match serde_json::from_str(line) {
                Ok(Value::Object(event)) => event,
                other => panic!("not an event: {other:?}"),
            })
            .collect()
    }

    fn text_of(session: Option<&str>) -> String {
        to_compact_text(&report(&events(), session).expect("valid timestamps"))
    }

    // The four literals below are `json.dumps(get_stats(...))` of the Python board on `LOG`.

    #[test]
    fn all_sessions_match_the_python_board() {
        assert_eq!(
            text_of(None),
            r#"{"since": "2025-12-15T07:00:00.000Z", "handBacks": {"count": 6, "delivered": 5, "notDelivered": 1, "deliveredMoreThanOnce": 1, "latencySeconds": {"p50": 1.0, "p90": 2.0, "max": 3.125}, "confirmed": 3, "unconfirmed": 2, "confirmationLatencySeconds": {"p50": 4.25, "p90": 57.5, "max": 57.5}}, "deployRequests": {"count": 3, "delivered": 3, "notDelivered": 0, "deliveredMoreThanOnce": 0, "latencySeconds": {"p50": 3.5, "p90": 4.25, "max": 4.25}, "confirmed": 1, "unconfirmed": 2, "confirmationLatencySeconds": {"p50": 18.5, "p90": 18.5, "max": 18.5}, "outcomes": {"queued": 2, "refused": 1, "superseded": 1, "null": 2}}, "watchers": {"started": 4, "endReasons": {"error": 4, "signal": 3, "input": 1, "null": 1}, "noEndRecorded": 0, "errors": {"boom": 2, "fork failed": 1, "null": 1}, "signals": {"SIGTERM": 2, "SIGINT": 1}}}"#
        );
    }

    #[test]
    fn one_session_matches_the_python_board() {
        assert_eq!(
            text_of(Some("s1")),
            r#"{"since": "2025-12-15T07:00:00.000Z", "handBacks": {"count": 5, "delivered": 4, "notDelivered": 1, "deliveredMoreThanOnce": 1, "latencySeconds": {"p50": 1.0, "p90": 3.125, "max": 3.125}, "confirmed": 3, "unconfirmed": 1, "confirmationLatencySeconds": {"p50": 4.25, "p90": 57.5, "max": 57.5}}, "deployRequests": {"count": 1, "delivered": 1, "notDelivered": 0, "deliveredMoreThanOnce": 0, "latencySeconds": {"p50": 1.5, "p90": 1.5, "max": 1.5}, "confirmed": 1, "unconfirmed": 0, "confirmationLatencySeconds": {"p50": 18.5, "p90": 18.5, "max": 18.5}, "outcomes": {"queued": 1, "superseded": 1}}, "watchers": {"started": 2, "endReasons": {"error": 2, "signal": 1}, "noEndRecorded": 0, "errors": {"boom": 1, "null": 1}, "signals": {"SIGTERM": 1}}}"#
        );
        assert_eq!(
            text_of(Some("s2")),
            r#"{"since": "2025-12-15T07:00:02.500Z", "handBacks": {"count": 1, "delivered": 1, "notDelivered": 0, "deliveredMoreThanOnce": 0, "latencySeconds": {"p50": 2.0, "p90": 2.0, "max": 2.0}, "confirmed": 0, "unconfirmed": 1, "confirmationLatencySeconds": null}, "deployRequests": {"count": 2, "delivered": 2, "notDelivered": 0, "deliveredMoreThanOnce": 0, "latencySeconds": {"p50": 3.5, "p90": 4.25, "max": 4.25}, "confirmed": 0, "unconfirmed": 2, "confirmationLatencySeconds": null, "outcomes": {"queued": 1, "null": 2}}, "watchers": {"started": 3, "endReasons": {"error": 2, "input": 1, "signal": 2, "null": 1}, "noEndRecorded": 1, "errors": {"boom": 1, "fork failed": 1}, "signals": {"SIGINT": 1, "SIGTERM": 1}}}"#
        );
    }

    #[test]
    fn an_unknown_session_has_no_figures() {
        assert_eq!(
            text_of(Some("nobody")),
            r#"{"since": null, "handBacks": {"count": 0, "delivered": 0, "notDelivered": 0, "deliveredMoreThanOnce": 0, "latencySeconds": null, "confirmed": 0, "unconfirmed": 0, "confirmationLatencySeconds": null}, "deployRequests": {"count": 0, "delivered": 0, "notDelivered": 0, "deliveredMoreThanOnce": 0, "latencySeconds": null, "confirmed": 0, "unconfirmed": 0, "confirmationLatencySeconds": null, "outcomes": {}}, "watchers": {"started": 0, "endReasons": {}, "noEndRecorded": 0, "errors": {}, "signals": {}}}"#
        );
    }

    #[test]
    fn typed_input_is_counted_apart_from_what_watchers_were_given() {
        let log = [
            ("handed_back", 1, json!({})),
            ("typed_sent", 1, json!({})),
            (
                "confirmed",
                1,
                json!({"input": "hand_back", "deliveries": 0, "seen": "typed"}),
            ),
            ("handed_back", 2, json!({})),
            ("typed_sent", 2, json!({})),
            // The mark came back although the sending seemed to fail.
            ("handed_back", 3, json!({})),
            ("typed_sent", 3, json!({})),
            ("typed_failed", 3, json!({})),
            (
                "confirmed",
                3,
                json!({"input": "hand_back", "deliveries": 0, "seen": "typed"}),
            ),
            // A watcher took over from a failed send.
            ("handed_back", 4, json!({})),
            ("typed_sent", 4, json!({})),
            ("typed_failed", 4, json!({})),
            ("delivered", 4, json!({"input": "hand_back"})),
            // Nothing reached the session.
            ("handed_back", 5, json!({})),
            ("typed_sent", 5, json!({})),
            ("sent_again", 5, json!({})),
            ("typed_sent", 5, json!({})),
            ("typed_failed", 5, json!({})),
            ("closed_by_user", 6, json!({})),
        ];
        let events: Vec<Event> = log
            .into_iter()
            .map(|(name, reference, more)| {
                let mut event = json!({
                    "at": "2025-12-15T07:00:00.000Z", "event": name,
                    "session": "s1", "item": "a", "ref": reference,
                });
                let event = event.as_object_mut().expect("an object");
                event.extend(more.as_object().expect("an object").clone());
                event.clone()
            })
            .collect();

        let stats = report(&events, None).expect("valid timestamps");

        assert_eq!(
            stats["handBacks"],
            json!({
                "count": 5, "delivered": 1, "notDelivered": 1, "deliveredMoreThanOnce": 0,
                "latencySeconds": {"p50": 0.0, "p90": 0.0, "max": 0.0},
                "confirmed": 2, "unconfirmed": 1, "confirmationLatencySeconds": null,
                "typed": {"count": 3, "confirmed": 2, "unconfirmed": 1},
            })
        );
        assert!(stats["deployRequests"].get("typed").is_none());
    }

    #[test]
    fn an_empty_session_is_no_filter() {
        assert_eq!(text_of(Some("")), text_of(None));
    }

    #[test]
    fn session_events_change_no_figure() {
        let session_event = |at: &str, session: &str| {
            json!({"at": at, "event": "session_event", "session": session, "hook_event": "Stop"})
                .as_object()
                .cloned()
                .expect("an object")
        };
        let mut mixed = Vec::new();
        for event in events() {
            for session in ["s1", "s2", "nobody"] {
                mixed.push(session_event("2025-12-15T06:00:00.000Z", session));
            }
            mixed.push(event);
        }
        mixed.push(session_event("not a time", "s1"));

        for session in [None, Some("s1"), Some("s2"), Some("nobody")] {
            let figures = report(&mixed, session).expect("valid timestamps");
            assert_eq!(to_compact_text(&figures), text_of(session), "{session:?}");
        }
    }

    #[test]
    fn percentiles_round_ties_to_even_like_python() {
        // round(2.5) is 2 and round(4.5) is 4, so the median of five is the second value and the
        // 90th percentile the fourth, where rounding half up would give the third and the fifth.
        let five = vec![5.0, 1.0, 4.0, 2.0, 3.0];
        assert_eq!(
            distribution(five),
            json!({"p50": 2.0, "p90": 4.0, "max": 5.0})
        );
        // round(1.5) is 2, and round(2.7) is 3.
        assert_eq!(
            distribution(vec![1.0, 2.0, 3.0]),
            json!({"p50": 2.0, "p90": 3.0, "max": 3.0})
        );
        // round(3.5) is 4, and round(6.3) is 6.
        assert_eq!(
            distribution(vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]),
            json!({"p50": 4.0, "p90": 6.0, "max": 7.0})
        );
    }

    #[test]
    fn a_single_value_is_every_percentile() {
        assert_eq!(
            distribution(vec![0.25]),
            json!({"p50": 0.25, "p90": 0.25, "max": 0.25})
        );
        assert_eq!(distribution(Vec::new()), Value::Null);
    }

    #[test]
    fn durations_are_exact_to_the_millisecond() {
        let seconds = seconds_between("2025-12-15T07:00:00.001Z", "2025-12-15T07:00:00.124Z");
        assert_eq!(to_compact_text(&seconds.expect("valid")), "0.123");
        let negative = seconds_between("2025-12-15T07:00:01.000Z", "2025-12-15T07:00:00.000Z");
        assert_eq!(to_compact_text(&negative.expect("valid")), "-1.0");
    }

    #[test]
    fn an_event_whose_time_cannot_be_read_is_an_error() {
        let events = [
            json!({"at": "yesterday", "event": "handed_back", "session": "s", "item": 1, "ref": 1}),
            json!({"at": "2025-12-15T07:00:00.000Z", "event": "delivered", "session": "s", "item": 1, "ref": 1, "input": "hand_back"}),
        ]
        .map(|event| event.as_object().cloned().expect("object"));

        let error = report(&events, None).expect_err("not a timestamp");
        assert!(error.to_string().contains("\"yesterday\""), "{error}");
    }
}
