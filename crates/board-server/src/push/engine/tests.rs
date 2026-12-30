use std::collections::{BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use board_core::board::Board;
use board_core::config::{PushSettings, StartSettings, TaskActivitySetting, UsageSettings};
use board_core::store::BOARD_VERSION;
use board_core::transcript::TranscriptTitles;
use board_desktop::presence::test_support::PresenceByHand;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::task::JoinHandle;
use tracing_subscriber::fmt::MakeWriter;

use super::super::message::tests::{AUTH, browser};
use super::super::sender::Failure;
use super::super::subscriptions::{Browser, Endpoint, NewSubscription, SwitchChange};
use super::*;
use crate::handlers::events;
use crate::name_check::NameCheckSettings;
use crate::routes::Id;
use crate::{App, Options};

const ORIGIN: &str = "https://mypc.tail1234.ts.net";
const SID: &str = "work";
const TITLE: &str = "Fix the build";
const SINCE: &str = "2026-01-02T03:04:05.000+00:00";
const BROKEN: Outcome = Outcome::Failed(Failure::Service(500));

/// A request as the push service and the browser see it.
#[derive(Debug, Clone)]
struct Sent {
    at: Instant,
    address: String,
    time_to_live: u64,
    urgency: String,
    topic: String,
    body: Value,
}

type Hook = Box<dyn Fn(&str) + Send + Sync>;

/// Stands in for the push services: holds what is sent, and accepts it unless told otherwise.
#[derive(Default)]
struct StandIn {
    sent: Mutex<Vec<Sent>>,
    answers: Mutex<VecDeque<Outcome>>,
    while_sending: OnceLock<Hook>,
}

impl PushSender for StandIn {
    fn send(&self, request: PushRequest) -> Outcome {
        let request = request.into_http();
        let header = |name: &str| {
            request
                .headers()
                .get(name)
                .map_or_default(|value| value.to_str().expect("text").to_owned())
        };
        let address = request.uri().to_string();
        let body = web_push_native::decrypt(request.body().clone(), &browser().0, &AUTH)
            .expect("decrypted");
        self.sent.lock().expect("lock").push(Sent {
            at: Instant::now(),
            address: address.clone(),
            time_to_live: header("ttl").parse().expect("seconds"),
            urgency: header("urgency"),
            topic: header("topic"),
            body: serde_json::from_slice(&body).expect("JSON"),
        });
        if let Some(hook) = self.while_sending.get() {
            hook(&address);
        }
        let answer = self.answers.lock().expect("lock").pop_front();
        answer.unwrap_or(Outcome::Accepted)
    }
}

fn config(root: &TempDir, notifications: PushNotifications) -> Config {
    let state_dir = root.path().join("state");
    Config {
        port: 7433,
        projects_dir: root.path().join("projects"),
        deploy_owners: BTreeSet::new(),
        listen: ListenAddresses::new(Vec::new(), vec!["mypc.tail1234.ts.net".into()]),
        control_sockets: None,
        search_path: None,
        start: StartSettings::defaults(None),
        push: PushSettings {
            notifications,
            ..PushSettings::defaults(Some(private(root)))
        },
        usage: UsageSettings::defaults(),
        task_activity: TaskActivitySetting::default(),
        changes_deny: board_core::task_changes::DenyList::default(),
        tag_edge: true,
        deploy_follow: false,
        state_dir,
    }
}

fn private(root: &TempDir) -> PathBuf {
    root.path().join("private")
}

/// A server with one live session, a stand-in for the push services, and a user whose presence
/// is set by hand.
struct Stage {
    _root: TempDir,
    _lifeline: File,
    state: Arc<AppState>,
    presence: PresenceByHand,
    service: Arc<StandIn>,
    shutdown: CancellationToken,
}

impl Stage {
    fn new(presence: Presence) -> Self {
        let root = tempfile::tempdir().expect("temporary directory");
        let service = Arc::new(StandIn::default());
        let presence = PresenceByHand::new("by hand", presence);
        let (sender, source) = (Arc::clone(&service), presence.clone());
        let started = Instant::now();
        let parts = PushParts {
            sender: Box::new(move || Ok(sender)),
            presence: Box::new(move |_| PresenceMonitor::new(vec![Box::new(source.clone())])),
            clock: Arc::new(move || epoch() + started.elapsed()),
        };
        let on = PushNotifications::On {
            private_directory: private(&root),
        };
        let shutdown = CancellationToken::new();
        let app = AppState::new(
            config(&root, on),
            shutdown.clone(),
            NameCheckSettings::default(),
        )
        .pushing_with(parts);
        let lifeline = app.lock().store().lifeline_file(SID);
        fs::create_dir_all(lifeline.parent().expect("a directory")).expect("made");
        let lifeline = File::create(lifeline).expect("lifeline");
        lifeline.lock().expect("held");
        let titles = TranscriptTitles {
            custom: Some(TITLE.to_owned()),
            automatic: None,
        };
        app.titles
            .replace(HashMap::from([(SID.to_owned(), titles)]));
        let stage = Self {
            _root: root,
            _lifeline: lifeline,
            state: Arc::new(app),
            presence,
            service,
            shutdown,
        };
        stage.decisions(&[]);
        stage
    }

    fn engine(&self) -> &Arc<PushEngine> {
        self.state.push.as_ref().expect("push is on")
    }

    fn subscribe(&self, number: usize) -> SubscriptionId {
        self.subscribe_with(number, ORIGIN, SwitchChange::default())
    }

    fn subscribe_with(
        &self,
        number: usize,
        origin: &str,
        switches: SwitchChange,
    ) -> SubscriptionId {
        let new = NewSubscription {
            endpoint: Endpoint::parse(&address(number)).expect("endpoint"),
            keys: browser().1,
            switches,
            origin: origin.to_owned(),
            browser: Browser::Safari,
        };
        self.engine()
            .subscriptions()
            .store(new, epoch())
            .expect("stored")
    }

    /// Starts the engine and lets its first look at the boards pass. The checks of a test are
    /// then a second away from the engine's own passes.
    async fn run(&self) -> JoinHandle<()> {
        let running = tokio::spawn(
            Arc::clone(self.engine()).run(Arc::clone(&self.state), self.shutdown.clone()),
        );
        seconds(1).await;
        running
    }

    fn write(&self, session: &Value, items: &Value) {
        let board = json!({
            "version": BOARD_VERSION,
            "session": session,
            "items": items,
            "deliveries": {},
        });
        let board = Board::from_value(board).expect("a board");
        self.state.lock().save(SID, &board).expect("saved");
    }

    /// Makes the decisions of these ids what the session waits for.
    fn decisions(&self, ids: &[&str]) {
        let items: serde_json::Map<String, Value> = ids
            .iter()
            .map(|id| {
                let item = json!({
                    "kind": "decision",
                    "title": format!("Decide {id}"),
                    "status": "open",
                });
                ((*id).to_owned(), item)
            })
            .collect();
        self.write(&json!({"archived": false}), &items.into());
    }

    fn derived(&self, derived: &Value) {
        self.write(
            &json!({"archived": false, "derivedState": derived}),
            &json!({}),
        );
    }

    fn answer_with(&self, answers: &[Outcome]) {
        *self.service.answers.lock().expect("lock") = answers.iter().copied().collect();
    }

    fn sent(&self) -> Vec<Sent> {
        self.service.sent.lock().expect("lock").clone()
    }

    /// The heading and body of what was sent so far, in order.
    fn texts(&self) -> Vec<String> {
        self.sent()
            .iter()
            .map(|sent| {
                let text = |member: &str| {
                    let text = &sent.body["notification"][member];
                    text.as_str().expect("a text").to_owned()
                };
                format!("{} | {}", text("title"), text("body"))
            })
            .collect()
    }

    /// The seconds between one send and the next.
    fn pauses(&self) -> Vec<u64> {
        self.sent()
            .windows(2)
            .map(|pair| {
                let pause = pair[1].at - pair[0].at + Duration::from_millis(500);
                pause.as_secs()
            })
            .collect()
    }
}

fn epoch() -> Timestamp {
    Timestamp::from_second(1_800_000_000).expect("time")
}

/// What is sent of the decision of this id.
fn decision(id: &str) -> String {
    format!("Decision to make | {TITLE}: Decide {id}")
}

fn address(number: usize) -> String {
    format!("https://web.push.apple.com/secret-token-{number}")
}

async fn seconds(count: u64) {
    tokio::time::sleep(Duration::from_secs(count)).await;
}

#[tokio::test(start_paused = true)]
async fn what_begins_while_the_user_is_at_the_host_is_sent_once_when_the_user_is_away() {
    let stage = Stage::new(Presence::AtHost);
    stage.subscribe(1);
    stage.subscribe(2);
    stage.run().await;

    stage.decisions(&["a"]);
    seconds(1200).await;
    assert_eq!(stage.texts(), [""; 0]);

    stage.presence.set(Presence::Away);
    seconds(4).await;
    let mut addresses: Vec<String> = stage.sent().into_iter().map(|sent| sent.address).collect();
    addresses.sort();
    assert_eq!(addresses, [address(1), address(2)]);

    seconds(600).await;
    assert_eq!(stage.sent().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_silenced_session_sends_nothing() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;
    let items = json!({"a": {"kind": "decision", "title": "Decide a", "status": "open"}});

    stage.write(
        &json!({"archived": false, "silenced": {"since": "2025-12-15T07:00:00.000Z"}}),
        &items,
    );
    seconds(600).await;
    assert_eq!(stage.texts(), [""; 0]);

    stage.write(&json!({"archived": false}), &items);
    seconds(600).await;
    assert_eq!(stage.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_paused_session_that_works_again_is_told_of_once() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;
    let session = json!({
        "archived": false,
        "derivedState": {
            "state": "working",
            "reason": "prompt",
            "since": "2025-12-15T07:10:00.000Z",
        },
        "pause": {
            "askedAt": "2025-12-15T07:00:00.000Z",
            "forced": false,
            "everTyped": true,
            "workedAgain": false,
            "pausedAt": "2025-12-15T07:01:00.000Z",
            "workingSince": "2025-12-15T07:10:00.000Z",
        },
    });

    stage.write(&session, &json!({}));
    seconds(600).await;
    stage.write(&session, &json!({}));
    seconds(600).await;

    assert_eq!(
        stage.texts(),
        [format!("Paused, but working again | {TITLE}")]
    );
}

#[tokio::test(start_paused = true)]
async fn what_is_answered_while_the_user_is_at_the_host_is_not_sent() {
    let stage = Stage::new(Presence::AtHost);
    stage.subscribe(1);
    stage.run().await;

    stage.decisions(&["a"]);
    seconds(60).await;
    stage.decisions(&[]);
    seconds(4).await;
    stage.presence.set(Presence::Away);
    seconds(60).await;

    assert_eq!(stage.texts(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn what_begins_while_the_user_is_away_is_sent_after_it_held_ten_seconds() {
    for presence in [Presence::Away, Presence::NoSignal] {
        let stage = Stage::new(presence);
        stage.subscribe(1);
        stage.run().await;

        stage.decisions(&["a"]);
        seconds(8).await;
        assert_eq!(stage.texts(), [""; 0], "{presence:?}");
        seconds(60).await;

        assert_eq!(stage.texts(), [decision("a")], "{presence:?}");
        let sent = &stage.sent()[0];
        assert_eq!(
            sent.body["notification"]["navigate"],
            format!("{ORIGIN}/#{SID}/item/a")
        );
        assert_eq!((sent.time_to_live, sent.urgency.as_str()), (86_400, "high"));
        assert_eq!(sent.topic.len(), 32);
        assert!(!sent.topic.contains(SID));
    }
}

#[tokio::test(start_paused = true)]
async fn a_push_holds_no_command_path_or_activity_of_the_calls_before_it() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    let board = Board::from_value(json!({
        "version": BOARD_VERSION,
        "session": {"archived": false, "initiativeDir": "/work/plan"},
        "items": {},
        "deliveries": {},
        "link": {
            "name": "api",
            "programPid": std::process::id(),
            "location": "host",
            "cwd": "/work",
        },
    }))
    .expect("a board");
    stage.state.lock().save(SID, &board).expect("saved");
    stage.run().await;

    let sid = Id::parse(SID).expect("an id");
    let of_a_call = |event: &str, tool: &str| {
        json!({
            "name": "api",
            "event": event,
            "at": SINCE,
            "tool": tool,
            "command": {"text": "quokka --fast"},
            "file": {"inWorkspace": {"directory": "/work/wombat", "path": "src/numbat.rs"}},
            "workspaces": [{"directory": "/work/wombat", "how": "named"}],
        })
    };
    let mut opened = of_a_call("PostToolUse", "Bash");
    opened["pullRequest"] = json!({
        "url": "https://github.com/example-owner/example-repo/pull/42",
        "repo": "example-owner/example-repo",
        "number": 42,
    });
    // What a task's row would say of its agent.
    let mut searched = of_a_call("PreToolUse", "WebSearch");
    searched["agentId"] = "a".into();
    searched["description"] = "Look up the wallaby".into();
    for event in [
        of_a_call("PreToolUse", "Bash"),
        searched,
        opened,
        of_a_call("PostToolUse", "Edit"),
        of_a_call("PermissionRequest", "Bash"),
    ] {
        let fields = event.as_object().expect("an object");
        let reply = events::take(Arc::clone(&stage.state), sid.clone(), fields).await;
        assert_eq!(reply.expect("a reply"), json!({"result": "taken"}));
    }
    seconds(60).await;

    let sent = stage.sent();
    assert!(!sent.is_empty());
    for push in sent {
        let payload = push.body.to_string();
        for private in ["quokka", "wombat", "numbat", "wallaby"] {
            assert!(!payload.contains(private), "{private} in {payload}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn what_ends_within_ten_seconds_is_not_sent() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;

    stage.decisions(&["a"]);
    seconds(8).await;
    stage.decisions(&[]);
    seconds(60).await;

    assert_eq!(stage.texts(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn what_waits_when_the_server_starts_or_a_device_subscribes_is_not_sent_to_it() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.decisions(&["a"]);
    stage.run().await;
    seconds(60).await;
    assert_eq!(stage.texts(), [""; 0]);

    stage.decisions(&["a", "b"]);
    seconds(4).await;
    stage.subscribe(2);
    seconds(60).await;

    assert_eq!(stage.texts(), [decision("b")]);
    assert_eq!(stage.sent()[0].address, address(1));
}

#[tokio::test(start_paused = true)]
async fn an_item_that_is_opened_again_is_sent() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.decisions(&["a"]);
    stage.run().await;

    stage.decisions(&[]);
    seconds(4).await;
    stage.decisions(&["a"]);
    seconds(60).await;

    assert_eq!(stage.texts(), [decision("a")]);
}

#[tokio::test(start_paused = true)]
async fn items_that_begin_together_are_one_push_and_a_later_one_is_its_own() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;

    stage.decisions(&["a", "b"]);
    seconds(6).await;
    stage.decisions(&["a", "b", "c"]);
    seconds(60).await;
    let three = format!("3 decisions to make | {TITLE}");
    assert_eq!(stage.texts(), [three.as_str()]);

    stage.decisions(&["a", "b", "c", "d"]);
    seconds(60).await;
    assert_eq!(stage.texts(), [three, decision("d")]);
}

#[tokio::test(start_paused = true)]
async fn what_was_sent_is_not_sent_again_after_the_user_came_and_went() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;
    stage.decisions(&["a"]);
    seconds(20).await;

    stage.presence.set(Presence::AtHost);
    seconds(20).await;
    stage.presence.set(Presence::Away);
    seconds(60).await;

    assert_eq!(stage.texts(), [decision("a")]);
}

#[tokio::test(start_paused = true)]
async fn each_device_is_sent_the_kinds_it_has_on() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    let turns_alone = SwitchChange {
        needs_you: Some(false),
        turn_ended: Some(true),
        ..SwitchChange::default()
    };
    stage.subscribe_with(2, ORIGIN, turns_alone);
    stage.run().await;

    stage.decisions(&["a"]);
    seconds(20).await;
    stage.derived(&json!({"state": "your_turn", "reason": "finished", "since": SINCE}));
    seconds(60).await;

    let sent = stage.sent();
    assert_eq!(
        stage.texts(),
        [decision("a"), format!("Turn ended | {TITLE}")]
    );
    assert_eq!(sent[0].address, address(1));
    assert_eq!(sent[1].address, address(2));
    assert_eq!(
        (sent[1].time_to_live, sent[1].urgency.as_str()),
        (4 * 60 * 60, "normal")
    );
}

/// The derived state of a session that stopped on its rate limit at `since`.
fn stopped(since: &str) -> Value {
    json!({
        "state": "your_turn",
        "reason": "error",
        "errorKind": "rate_limit",
        "since": since,
    })
}

#[tokio::test(start_paused = true)]
async fn a_stop_on_an_error_is_sent_once_as_something_that_needs_the_user() {
    let stop = format!("Stopped on an error | {TITLE}: the rate limit was reached");
    let stage = Stage::new(Presence::Away);
    let without_turns = SwitchChange {
        needs_you: Some(true),
        turn_ended: Some(false),
        ..SwitchChange::default()
    };
    stage.subscribe_with(1, ORIGIN, without_turns);
    let turns_alone = SwitchChange {
        needs_you: Some(false),
        turn_ended: Some(true),
        ..SwitchChange::default()
    };
    stage.subscribe_with(2, ORIGIN, turns_alone);
    stage.run().await;

    stage.derived(&stopped(SINCE));
    seconds(5).await;
    assert_eq!(stage.sent().len(), 0);
    seconds(60).await;

    let sent = stage.sent();
    assert_eq!(stage.texts(), [stop.as_str()]);
    assert_eq!(sent[0].address, address(1));
    assert_eq!(
        (sent[0].time_to_live, sent[0].urgency.as_str()),
        (86_400, "high")
    );

    stage.derived(&stopped("2026-03-01T11:00:00.000Z"));
    seconds(60).await;
    assert_eq!(stage.texts(), [stop.as_str(), stop.as_str()]);
    assert_eq!(stage.sent()[1].address, address(1));
}

#[tokio::test(start_paused = true)]
async fn a_stop_on_an_error_that_the_session_works_on_from_at_once_is_not_sent() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;

    stage.derived(&stopped(SINCE));
    seconds(5).await;
    stage.derived(&json!({
        "state": "working", "reason": "prompt", "since": "2026-03-01T11:00:00.000Z",
    }));
    seconds(60).await;

    assert_eq!(stage.sent().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_report_is_sent_by_its_title_to_the_devices_that_have_reports_on() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    let no_reports = SwitchChange {
        reports: Some(false),
        ..SwitchChange::default()
    };
    stage.subscribe_with(2, ORIGIN, no_reports);
    stage.run().await;

    let report = json!({
        "kind": "report",
        "title": "Why the build broke",
        "body": "The cache was stale.",
        "status": "open",
    });
    stage.write(&json!({"archived": false}), &json!({"why": report}));
    seconds(60).await;

    let sent = stage.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].address, address(1));
    assert_eq!(
        stage.texts(),
        [format!("Report to read | {TITLE}: Why the build broke")]
    );
    assert_eq!(sent[0].body["item"], "why");
    assert!(!sent[0].body.to_string().contains("The cache was stale."));
    assert_eq!(
        (sent[0].time_to_live, sent[0].urgency.as_str()),
        (86_400, "normal")
    );
}

#[tokio::test(start_paused = true)]
async fn a_block_opens_control() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;

    stage.derived(&json!({"state": "blocked", "since": SINCE}));
    seconds(60).await;

    let sent = stage.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].body["notification"]["navigate"],
        format!("{ORIGIN}/#{SID}/control")
    );
    assert_eq!(sent[0].body["view"], "control");
    assert_eq!(
        (sent[0].time_to_live, sent[0].urgency.as_str()),
        (86_400, "high")
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_whose_origin_is_not_configured_is_sent_nothing() {
    let stage = Stage::new(Presence::Away);
    let devices = [
        "https://other.tail1234.ts.net",
        "http://mypc.tail1234.ts.net:7433",
        "https://localhost",
        "https://192.168.1.5",
        "https://pc.lan",
    ]
    .iter()
    .enumerate()
    .map(|(number, origin)| stage.subscribe_with(number, origin, SwitchChange::default()))
    .collect::<Vec<_>>();
    stage.run().await;

    stage.decisions(&["a"]);
    seconds(60).await;
    stage.engine().send_test(None).await;

    assert_eq!(stage.texts(), [""; 0]);
    for device in devices {
        let last = stage.engine().last_send(&device).expect("tried");
        assert_eq!(last.result, SendResult::OriginNotConfigured);
    }
}

#[tokio::test(start_paused = true)]
async fn a_push_that_does_not_get_through_is_tried_three_more_times() {
    let stage = Stage::new(Presence::Away);
    let device = stage.subscribe(1);
    stage.run().await;
    stage.answer_with(&[BROKEN; 5]);

    stage.decisions(&["a"]);
    seconds(600).await;

    assert_eq!(stage.pauses(), [5, 30, 120]);
    let last = stage.sent()[3].clone();
    assert!((86_240..=86_245).contains(&last.time_to_live), "{last:?}");
    let last = stage.engine().last_send(&device).expect("sent");
    assert_eq!(last.result, SendResult::Answered(BROKEN));
    assert_eq!(
        last.result.to_string(),
        "the push service failed with status 500"
    );
}

#[tokio::test(start_paused = true)]
async fn a_push_that_got_through_or_was_refused_is_not_tried_again() {
    for (first, expected) in [
        (&[BROKEN, Outcome::Accepted][..], 2),
        (&[Outcome::Refused { status: 403 }][..], 1),
    ] {
        let stage = Stage::new(Presence::Away);
        stage.subscribe(1);
        stage.run().await;
        stage.answer_with(first);

        stage.decisions(&["a"]);
        seconds(600).await;

        assert_eq!(stage.sent().len(), expected);
        assert_eq!(stage.engine().subscriptions().list().len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_push_is_not_tried_again_once_its_notice_or_device_is_gone() {
    let without_the_item: fn(&Stage, &SubscriptionId) = |stage, _| stage.decisions(&[]);
    let without_the_device: fn(&Stage, &SubscriptionId) = |stage, device| {
        let subscriptions = stage.engine().subscriptions();
        assert!(
            subscriptions
                .remove_by_id(device.as_str())
                .expect("removed")
        );
    };
    for change in [without_the_item, without_the_device] {
        let stage = Stage::new(Presence::Away);
        let device = stage.subscribe(1);
        stage.run().await;
        stage.answer_with(&[BROKEN]);
        stage.decisions(&["a"]);
        seconds(12).await;
        assert_eq!(stage.sent().len(), 1);

        change(&stage, &device);
        seconds(600).await;

        assert_eq!(stage.sent().len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_push_that_did_not_get_through_is_held_while_the_user_is_back() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;
    stage.answer_with(&[BROKEN]);
    stage.decisions(&["a"]);
    seconds(12).await;

    stage.presence.set(Presence::AtHost);
    seconds(600).await;
    assert_eq!(stage.sent().len(), 1);
    stage.presence.set(Presence::Away);
    seconds(60).await;

    assert_eq!(stage.sent().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_subscription_that_has_ended_is_removed() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.run().await;
    stage.answer_with(&[Outcome::Gone]);

    stage.decisions(&["a"]);
    seconds(60).await;
    stage.decisions(&["a", "b"]);
    seconds(60).await;

    assert_eq!(stage.sent().len(), 1);
    assert_eq!(stage.engine().subscriptions().list().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_to_a_device_before_the_time_its_push_service_names() {
    let stage = Stage::new(Presence::Away);
    let device = stage.subscribe(1);
    stage.run().await;
    let until = (stage.engine().clock)() + Duration::from_secs(100);
    stage.answer_with(&[Outcome::Wait { until: Some(until) }]);

    stage.decisions(&["a"]);
    seconds(20).await;
    stage.decisions(&["a", "b"]);
    seconds(60).await;
    let tested = stage.engine().send_test(Some(&device)).await;
    assert!(matches!(
        tested[..],
        [(_, SendResult::Answered(Outcome::Wait { .. }))]
    ));
    assert_eq!(stage.texts(), [decision("a")]);

    seconds(60).await;
    let mut texts = stage.texts();
    texts.sort();
    assert_eq!(texts, [decision("a"), decision("a"), decision("b")]);
    let waited = stage.sent()[1].at - stage.sent()[0].at;
    assert!(waited >= Duration::from_secs(80), "{waited:?}");
}

#[tokio::test(start_paused = true)]
async fn a_push_is_given_up_when_the_named_time_is_after_its_end() {
    let stage = Stage::new(Presence::Away);
    let turns = SwitchChange {
        turn_ended: Some(true),
        ..SwitchChange::default()
    };
    stage.subscribe_with(1, ORIGIN, turns);
    stage.run().await;
    let until = epoch() + Duration::from_mins(4 * 60 + 1);
    stage.answer_with(&[Outcome::Wait { until: Some(until) }]);

    stage.derived(&json!({"state": "your_turn", "reason": "finished", "since": SINCE}));
    seconds(4 * 60 * 60 + 300).await;

    assert_eq!(stage.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_slow_push_service_holds_up_neither_another_device_nor_the_boards() {
    const PATIENCE: Duration = Duration::from_secs(20);

    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    stage.subscribe(2);
    let (other_was_sent, other) = mpsc::channel();
    let other = Mutex::new(other);
    let app = Arc::downgrade(&stage.state);
    let failures = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&failures);
    let hook: Hook = Box::new(move |sent_to| {
        if sent_to == address(2) {
            other_was_sent.send(()).expect("told");
            return;
        }
        let (locked, was_locked) = mpsc::channel();
        let app = app.upgrade().expect("running");
        std::thread::spawn(move || {
            drop(app.lock());
            let _ = locked.send(());
        });
        let lock_is_free = was_locked.recv_timeout(PATIENCE).is_ok();
        let other_is_sent = other.lock().expect("lock").recv_timeout(PATIENCE).is_ok();
        if !lock_is_free || !other_is_sent {
            counted.fetch_add(1, Ordering::Relaxed);
        }
    });
    assert!(stage.service.while_sending.set(hook).is_ok());
    stage.run().await;

    stage.decisions(&["a"]);
    seconds(60).await;

    assert_eq!(stage.sent().len(), 2);
    assert_eq!(failures.load(Ordering::Relaxed), 0);
}

#[tokio::test(start_paused = true)]
async fn the_engine_ends_with_the_server_while_a_retry_waits() {
    let stage = Stage::new(Presence::Away);
    stage.subscribe(1);
    let running = stage.run().await;
    stage.answer_with(&[BROKEN]);
    stage.decisions(&["a"]);
    seconds(12).await;

    let asked = Instant::now();
    stage.shutdown.cancel();
    running.await.expect("ended");
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(stage.engine().presence().signal, None);

    seconds(600).await;
    assert_eq!(stage.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_test_notification_is_sent_at_once_wherever_the_user_is() {
    let stage = Stage::new(Presence::AtHost);
    let device = stage.subscribe(1);
    stage.subscribe(2);
    stage.run().await;

    let one = stage.engine().send_test(Some(&device)).await;
    assert_eq!(one, [(device, SendResult::Answered(Outcome::Accepted))]);
    let all = stage.engine().send_test(None).await;
    assert_eq!(all.len(), 2);

    assert_eq!(stage.texts(), ["Test notification | From the board"; 3]);
    let sent = stage.sent();
    assert_eq!(sent[0].address, address(1));
    assert_eq!(
        sent[0].body["notification"]["navigate"],
        format!("{ORIGIN}/")
    );
    assert_eq!(sent[0].body["sid"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn an_announcement_leaves_out_the_devices_named_and_is_tried_once() {
    let stage = Stage::new(Presence::AtHost);
    let left_out = stage.subscribe(1);
    let device = stage.subscribe(2);
    stage.run().await;
    stage.answer_with(&[BROKEN]);

    let results = stage
        .engine()
        .announce(Announcement::Test, "Hello", &HashSet::from([left_out]))
        .await;
    seconds(600).await;

    assert_eq!(results, [(device, SendResult::Answered(BROKEN))]);
    assert_eq!(stage.texts(), ["Test notification | Hello"]);
    assert_eq!(stage.sent()[0].address, address(2));
}

#[tokio::test(start_paused = true)]
async fn with_push_notifications_off_nothing_of_them_starts() {
    let root = tempfile::tempdir().expect("temporary directory");
    let used = Arc::new(AtomicUsize::new(0));
    let (sender_made, presence_started) = (Arc::clone(&used), Arc::clone(&used));
    let push = PushParts {
        sender: Box::new(move || {
            sender_made.fetch_add(1, Ordering::Relaxed);
            Ok(Arc::new(StandIn::default()))
        }),
        presence: Box::new(move |_| {
            presence_started.fetch_add(1, Ordering::Relaxed);
            PresenceMonitor::new(Vec::new())
        }),
        clock: Arc::new(epoch),
    };
    let app = App::build(
        config(&root, PushNotifications::Off(PushOff::NotOn)),
        Options {
            push,
            ..Options::default()
        },
    );

    let running = app.spawn_background().expect("tasks");
    seconds(60).await;
    app.shutdown().cancel();
    running.await.expect("ended");

    assert!(matches!(
        app.state.push,
        Err(PushUnavailable::Off(PushOff::NotOn))
    ));
    assert_eq!(used.load(Ordering::Relaxed), 0);
    assert!(!private(&root).exists());
}

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("lock").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Captured {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

#[tokio::test(start_paused = true)]
async fn the_log_tells_of_a_failure_without_an_endpoint_a_key_or_a_title() {
    let log = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(log.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    // While only one dispatcher exists, a log line first reached on the thread of another test is
    // switched off for all threads.
    let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let stage = Stage::new(Presence::Away);
    let device = stage.subscribe(1);
    stage.run().await;
    stage.answer_with(&[
        BROKEN,
        Outcome::Wait { until: None },
        Outcome::Refused { status: 403 },
    ]);

    stage.decisions(&["a"]);
    seconds(600).await;

    let log = String::from_utf8(log.0.lock().expect("lock").clone()).expect("text");
    assert!(log.contains(device.as_str()), "{log}");
    assert!(log.contains("refused it with status 403"), "{log}");
    let key = stage.engine().keys().key().expect("the key").public();
    for secret in ["secret-token", TITLE, "Decide a", &key] {
        assert!(!log.contains(secret), "{log}");
    }
}
