//! What a push says: the JSON a browser shows by itself, as a declarative push message, and which
//! the page's service worker reads as well.

use std::borrow::Cow;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use board_core::config::BOARD_NAME;
use board_core::notices::{DEPLOYS, Kind, Notice};
use board_core::uri_component;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::message::{MAX_BODY_BYTES, Topic, Urgency};

/// The value by which a browser knows a declarative push message.
const DECLARATIVE: u16 = 8030;
const TOPIC_CHARS: usize = 32;
/// The tag of many items at once grows with their ids, and it is in the message twice.
const MAX_TAG_BYTES: usize = 400;
/// The id of an item has no longest length, and it is in the message twice. An item with a longer
/// one is not named, so a click opens its session alone.
const MAX_ITEM_BYTES: usize = 400;

const HOUR: Duration = Duration::from_hours(1);
const NEEDS_YOU_LIFETIME: Duration = Duration::from_hours(24);
const REPORT_LIFETIME: Duration = Duration::from_hours(24);
const TURN_LIFETIME: Duration = Duration::from_hours(4);

/// What is sent at once, wherever the user is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Announcement {
    /// The user tries out whether pushes arrive.
    Test,
}

impl Announcement {
    const fn heading(self) -> &'static str {
        match self {
            Self::Test => "Test notification",
        }
    }

    const fn tag(self) -> &'static str {
        match self {
            Self::Test => "agent-board test",
        }
    }

    const fn lifetime(self) -> Duration {
        match self {
            Self::Test => HOUR,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Notification {
    heading: String,
    body: String,
    tag: String,
    /// The session a click opens, or [`DEPLOYS`] for their place, `None` for the board's first
    /// page.
    sid: Option<String>,
    view: Option<&'static str>,
    /// The item of the session, or the queue entry, a click opens.
    item: Option<String>,
    pub urgency: Urgency,
    pub lifetime: Duration,
}

impl Notification {
    pub fn of_notice(notice: &Notice) -> Self {
        let shown = notice.shown();
        let (urgency, lifetime) = match notice.kind {
            Kind::Items | Kind::Blocked | Kind::Error | Kind::WorkingAgain | Kind::Deploy => {
                (Urgency::High, NEEDS_YOU_LIFETIME)
            }
            Kind::Reports => (Urgency::Normal, REPORT_LIFETIME),
            Kind::Turn => (Urgency::Normal, TURN_LIFETIME),
        };
        let tag = if shown.tag.len() > MAX_TAG_BYTES {
            format!("{BOARD_NAME} {}", digest(&shown.tag))
        } else {
            shown.tag
        };
        Self {
            heading: shown.heading,
            body: shown.body,
            tag,
            sid: Some(shown.sid),
            view: shown.view,
            item: shown.item.filter(|item| item.len() <= MAX_ITEM_BYTES),
            urgency,
            lifetime,
        }
    }

    pub fn of_announcement(kind: Announcement, text: &str) -> Self {
        Self {
            heading: kind.heading().to_owned(),
            body: text.to_owned(),
            tag: kind.tag().to_owned(),
            sid: None,
            view: None,
            item: None,
            urgency: Urgency::High,
            lifetime: kind.lifetime(),
        }
    }

    /// The topic of the message, from which the push service cannot read the tag.
    pub fn topic(&self) -> Option<Topic> {
        Topic::new(&digest(&self.tag))
    }

    /// The message for a device that has the board at `origin`, its body cut so that it fits.
    pub fn message(&self, origin: &str) -> Vec<u8> {
        let around = self.json(origin, "").len();
        let body = cut(&self.body, MAX_BODY_BYTES.saturating_sub(around));
        self.json(origin, &body).into_bytes()
    }

    fn json(&self, origin: &str, body: &str) -> String {
        let mut message = json!({
            "web_push": DECLARATIVE,
            "notification": {
                "title": self.heading,
                "body": body,
                "navigate": self.address(origin),
                "tag": self.tag,
            },
            "sid": self.sid,
            "view": self.view,
            "tag": self.tag,
        });
        if let Some(item) = &self.item {
            message["item"] = item.as_str().into();
        }
        message.to_string()
    }

    fn address(&self, origin: &str) -> String {
        let Some(sid) = &self.sid else {
            return format!("{origin}/");
        };
        let within = match (&self.item, self.view) {
            (Some(entry), _) if sid == DEPLOYS => format!("/{}", uri_component::encode(entry)),
            (Some(item), _) => format!("/item/{}", uri_component::encode(item)),
            (None, Some(view)) => format!("/{view}"),
            (None, None) => String::new(),
        };
        format!("{origin}/#{}{within}", uri_component::encode(sid))
    }
}

fn digest(tag: &str) -> String {
    let mut encoded = URL_SAFE_NO_PAD.encode(Sha256::digest(tag.as_bytes()));
    encoded.truncate(TOPIC_CHARS);
    encoded
}

/// `text`, cut at the border of a character to take at most `room` bytes when written as JSON.
fn cut(text: &str, room: usize) -> Cow<'_, str> {
    const MARK: char = '…';

    if written_length(text) <= room {
        return Cow::Borrowed(text);
    }
    let Some(room) = room.checked_sub(MARK.len_utf8()) else {
        return Cow::Borrowed("");
    };
    let mut used = 0;
    let mut kept: String = text
        .chars()
        .take_while(|&character| {
            used += written_char_length(character);
            used <= room
        })
        .collect();
    kept.push(MARK);
    Cow::Owned(kept)
}

/// How many bytes `text` takes inside the quotes of a JSON string.
fn written_length(text: &str) -> usize {
    text.chars().map(written_char_length).sum()
}

const fn written_char_length(character: char) -> usize {
    match character {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        '\0'..='\u{1f}' => 6,
        _ => character.len_utf8(),
    }
}

#[cfg(test)]
mod tests {
    use board_core::notices::{Entry, Subject, Waiting, notices, notices_of_deploys};
    use serde_json::Value;

    use super::*;

    const ORIGIN: &str = "https://mypc.tail1234.ts.net";

    fn notice(kind: Kind, title: &str, ids: &[&str]) -> Notice {
        let entries: Vec<Entry> = ids
            .iter()
            .map(|id| Entry {
                key: format!("s 1/{id}"),
                id: (*id).to_owned(),
                of: match kind {
                    Kind::Items => Subject::Decision,
                    Kind::Reports => Subject::Report,
                    Kind::Blocked => Subject::Question,
                    Kind::Error => Subject::Error,
                    Kind::Turn => Subject::Turn,
                    Kind::WorkingAgain => Subject::WorkingAgain,
                    Kind::Deploy => Subject::DeployHeld,
                },
                detail: Some(format!("About {id}")),
                waiting: matches!(kind, Kind::Items | Kind::Reports).then(Waiting::default),
            })
            .collect();
        Notice {
            sid: "s 1".to_owned(),
            title: title.to_owned(),
            kind,
            keys: entries.iter().map(|entry| entry.key.clone()).collect(),
            entries,
        }
    }

    fn message(notice: &Notice) -> Value {
        let message = Notification::of_notice(notice).message(ORIGIN);
        assert!(message.len() <= MAX_BODY_BYTES, "{}", message.len());
        serde_json::from_slice(&message).expect("JSON")
    }

    #[test]
    fn the_message_of_an_item_opens_it_and_a_page_that_knows_no_items_opens_its_session() {
        assert_eq!(
            message(&notice(Kind::Items, "Fix the build", &["a"])),
            json!({
                "web_push": 8030,
                "notification": {
                    "title": "Decision to make",
                    "body": "Fix the build: About a",
                    "navigate": "https://mypc.tail1234.ts.net/#s%201/item/a",
                    "tag": "agent-board s 1 a",
                },
                "sid": "s 1",
                "view": null,
                "tag": "agent-board s 1 a",
                "item": "a",
            })
        );
    }

    #[test]
    fn the_message_of_a_report_has_its_title_and_opens_it() {
        assert_eq!(
            message(&notice(Kind::Reports, "Fix the build", &["a"])),
            json!({
                "web_push": 8030,
                "notification": {
                    "title": "Report to read",
                    "body": "Fix the build: About a",
                    "navigate": "https://mypc.tail1234.ts.net/#s%201/item/a",
                    "tag": "agent-board s 1 reports a",
                },
                "sid": "s 1",
                "view": null,
                "tag": "agent-board s 1 reports a",
                "item": "a",
            })
        );
    }

    #[test]
    fn the_message_of_several_items_opens_the_one_that_has_waited_longest() {
        let decision = |id: &str, created_at: &str| {
            json!({
                "id": id, "kind": "decision", "status": "open", "title": "Which one?",
                "createdAt": created_at,
            })
        };
        let session = json!({
            "id": "s",
            "live": true,
            "items": [
                decision("newer", "2026-03-02T10:00:00Z"),
                decision("older", "2026-03-02T09:00:00Z"),
            ],
        });
        let notices = notices(&session);
        let [notice] = notices.as_slice() else {
            panic!("one notice: {notices:?}");
        };

        let message = message(notice);

        assert_eq!(message["notification"]["title"], "2 decisions to make");
        assert_eq!(message["notification"]["body"], "Untitled session");
        assert_eq!(
            message["notification"]["navigate"],
            "https://mypc.tail1234.ts.net/#s/item/older"
        );
        assert_eq!(message["item"], "older");
    }

    #[test]
    fn the_message_of_an_ended_turn_opens_the_session_and_names_no_item() {
        let message = message(&notice(Kind::Turn, "Fix the build", &["a"]));

        assert_eq!(
            message["notification"]["navigate"],
            "https://mypc.tail1234.ts.net/#s%201"
        );
        assert_eq!(message.get("item"), None);
    }

    fn message_of_call(call: &Value) -> Value {
        let notices = notices_of_deploys(&json!({"calls": [call]}));
        let [notice] = notices.as_slice() else {
            panic!("one notice: {notices:?}");
        };
        message(notice)
    }

    #[test]
    fn the_message_of_a_held_deployment_opens_it() {
        let call = json!({
            "key": "held:deploy-example-org-shop-42:5",
            "kind": "held",
            "id": "deploy-example-org-shop-42",
            "repo": "shop",
            "number": 42,
        });

        assert_eq!(
            message_of_call(&call),
            json!({
                "web_push": 8030,
                "notification": {
                    "title": "Deploy waits for your signal",
                    "body": "shop #42",
                    "navigate":
                        "https://mypc.tail1234.ts.net/#deploys/deploy-example-org-shop-42",
                    "tag": "agent-board deploys held:deploy-example-org-shop-42:5",
                },
                "sid": "deploys",
                "view": null,
                "tag": "agent-board deploys held:deploy-example-org-shop-42:5",
                "item": "deploy-example-org-shop-42",
            })
        );
    }

    #[test]
    fn the_message_of_a_hub_to_accept_opens_the_place_of_the_deployments() {
        let message = message_of_call(&json!({"key": "accept:s-1", "kind": "accept"}));

        assert_eq!(
            message["notification"]["navigate"],
            "https://mypc.tail1234.ts.net/#deploys"
        );
        assert_eq!(message.get("item"), None);
    }

    #[test]
    fn the_message_of_a_stop_on_an_error_holds_its_words_and_nothing_else_of_it() {
        let notices = notices(&json!({
            "id": "s",
            "live": true,
            "displayedTitle": "Fix the build",
            "excerpt": "API Error: sk-made-up-token",
            "derivedState": {
                "state": "your_turn", "reason": "error", "errorKind": "rate_limit",
                "since": "2026-03-01T10:05:00.000Z",
            },
        }));
        let [notice] = notices.as_slice() else {
            panic!("one notice: {notices:?}");
        };

        assert_eq!(
            message(notice),
            json!({
                "web_push": 8030,
                "notification": {
                    "title": "Stopped on an error",
                    "body": "Fix the build: the rate limit was reached",
                    "navigate": "https://mypc.tail1234.ts.net/#s",
                    "tag": "agent-board s error 2026-03-01T10:05:00.000Z",
                },
                "sid": "s",
                "view": null,
                "tag": "agent-board s error 2026-03-01T10:05:00.000Z",
            })
        );
    }

    #[test]
    fn an_announcement_opens_the_first_page_and_names_no_item() {
        let message = Notification::of_announcement(Announcement::Test, "It works").message(ORIGIN);
        let message: Value = serde_json::from_slice(&message).expect("JSON");

        assert_eq!(
            message["notification"]["navigate"],
            "https://mypc.tail1234.ts.net/"
        );
        assert_eq!(message.get("item"), None);
    }

    #[test]
    fn the_message_of_a_block_opens_control() {
        let message = message(&notice(Kind::Blocked, "Fix the build", &["a"]));

        assert_eq!(
            message["notification"]["navigate"],
            "https://mypc.tail1234.ts.net/#s%201/control"
        );
        assert_eq!(message["view"], "control");
        assert_eq!(message.get("item"), None);
    }

    #[test]
    fn a_body_of_any_length_and_script_is_cut_at_its_end_and_the_heading_is_whole() {
        for filler in ["a", "ż", "\u{1f600}", "\"", "\n", "\u{1}"] {
            let long = filler.repeat(5000);
            for (title, detail) in [(long.as_str(), "Short"), ("Short", long.as_str())] {
                let mut notice = notice(Kind::Items, title, &["a"]);
                notice.entries[0].detail = Some(detail.to_owned());

                let message = message(&notice);

                assert_eq!(message["notification"]["title"], "Decision to make");
                let body = message["notification"]["body"].as_str().expect("a body");
                let kept = body.strip_suffix('…').expect("a cut body");
                assert!(format!("{title}: {detail}").starts_with(kept));
                assert!(kept.chars().count() > 300, "{}", kept.len());
            }
        }
    }

    #[test]
    fn many_items_with_long_ids_fit() {
        let ids: Vec<String> = (0..60).map(|n| format!("{n}-{}", "x".repeat(60))).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();

        let message = message(&notice(Kind::Items, "Fix the build", &ids));

        assert_eq!(message["notification"]["title"], "60 decisions to make");
        assert_eq!(message["notification"]["body"], "Fix the build");
    }

    #[test]
    fn an_item_is_named_unless_its_id_leaves_too_little_room_for_the_texts() {
        // The longest that is still the name of a board file.
        let sid = "s".repeat(250);
        let of_item = |item: &str| {
            let mut notice = notice(Kind::Items, "Fix the build", &[item]);
            notice.sid.clone_from(&sid);
            message(&notice)
        };
        let session = format!("{ORIGIN}/#{sid}");
        let longest = "x".repeat(MAX_ITEM_BYTES);

        let named = of_item(&longest);
        assert_eq!(named["item"], longest.as_str());
        assert_eq!(
            named["notification"]["navigate"],
            format!("{session}/item/{longest}")
        );
        assert_eq!(named["notification"]["title"], "Decision to make");

        let unnamed = of_item(&"x".repeat(5000));
        assert_eq!(unnamed.get("item"), None);
        assert_eq!(unnamed["notification"]["navigate"], session);
        assert_eq!(unnamed["notification"]["title"], "Decision to make");
        let body = unnamed["notification"]["body"].as_str().expect("a body");
        assert!(body.starts_with("Fix the build: About x"), "{body}");
    }

    #[test]
    fn the_topic_tells_the_push_service_nothing_of_the_tag() {
        let item = Notification::of_notice(&notice(Kind::Items, "Fix the build", &["secret-id"]));
        let other = Notification::of_notice(&notice(Kind::Items, "Fix the build", &["other-id"]));

        let topic = item.topic().expect("a topic");

        assert!(!format!("{topic:?}").contains("secret-id"));
        assert_eq!(item.topic(), Some(topic.clone()));
        assert_ne!(other.topic(), Some(topic));
    }
}
