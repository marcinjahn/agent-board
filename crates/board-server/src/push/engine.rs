//! The task that looks at the boards and sends each subscribed device what newly waits for the
//! user, once the user is away. What is due is decided in [`super::decision`].

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use board_core::config::{Config, PushNotifications, PushOff};
use board_core::listen::ListenAddresses;
use board_core::notices::{Notice, notices, notices_of_deploys};
use board_core::private_directory::PrivateDirectory;
use board_desktop::presence::compositor::{CompositorIdle, SocketSearch};
use board_desktop::presence::{Presence, PresenceMonitor, PresenceReading};
use futures_util::future::join_all;
use jiff::Timestamp;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::decision::{Decisions, Due, Waiting};
use super::key::PushKeyStore;
use super::message::{Message, PushRequest};
use super::notification::{Announcement, Notification};
use super::sender::{self, HttpsSender, Outcome, PushSender};
use super::subscriptions::{
    Subscription, SubscriptionId, SubscriptionStore, SubscriptionStoreError,
};
use super::tls::TlsUnavailable;
use crate::error::{Error, chain};
use crate::handlers;
use crate::state::{AppState, Locked};

const PASS_INTERVAL: Duration = Duration::from_secs(2);
/// The waits before the tries that follow a first one that did not get through.
const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(120),
];
/// A wait a push service names is cut to this, which no message outlives.
const LONGEST_WAIT: Duration = Duration::from_hours(24);
const TEST_TEXT: &str = "From the board";

type MakeSender = Box<dyn FnOnce() -> Result<Arc<dyn PushSender>, TlsUnavailable> + Send + Sync>;
type StartPresence = Box<dyn Fn(Duration) -> PresenceMonitor + Send + Sync>;
type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// What the engine works with. Nothing of it is called while push notifications are off.
pub(crate) struct PushParts {
    pub sender: MakeSender,
    /// Starts to watch the user's presence, for a user who counts as away after the time given.
    pub presence: StartPresence,
    pub clock: Clock,
}

impl Default for PushParts {
    fn default() -> Self {
        Self {
            sender: Box::new(|| Ok(Arc::new(HttpsSender::new()?))),
            presence: Box::new(watch_compositor),
            clock: Arc::new(Timestamp::now),
        }
    }
}

fn watch_compositor(away_after: Duration) -> PresenceMonitor {
    match CompositorIdle::start(SocketSearch::of_this_process(), away_after) {
        Ok(source) => PresenceMonitor::new(vec![Box::new(source)]),
        Err(error) => {
            tracing::warn!(
                "cannot watch whether the user is at this computer, so push notifications are \
                 sent as if the user were away: {error}"
            );
            PresenceMonitor::new(Vec::new())
        }
    }
}

/// Why there are no push notifications.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PushUnavailable {
    #[error("push notifications are off: {}", .0.reason())]
    Off(PushOff),
    #[error(transparent)]
    Subscriptions(#[from] SubscriptionStoreError),
}

impl PushUnavailable {
    /// Why push notifications are off, as it is shown.
    pub fn reason(&self) -> String {
        match self {
            Self::Off(off) => off.reason().to_owned(),
            Self::Subscriptions(error) => error.to_string(),
        }
    }
}

/// What became of a push to one device, told without anything of the subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SendResult {
    Answered(Outcome),
    /// The device has the board at an address that is no longer configured.
    OriginNotConfigured,
    NoKey,
    NoMessage,
    NoTls(TlsUnavailable),
}

impl fmt::Display for SendResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Answered(Outcome::Accepted) => formatter.write_str("accepted"),
            Self::Answered(Outcome::Gone) => formatter.write_str("the subscription has ended"),
            Self::Answered(Outcome::Wait { .. }) => {
                formatter.write_str("the push service asks to wait")
            }
            Self::Answered(Outcome::Refused { status }) => {
                write!(
                    formatter,
                    "the push service refused it with status {status}"
                )
            }
            Self::Answered(Outcome::Failed(failure)) => failure.fmt(formatter),
            Self::OriginNotConfigured => {
                formatter.write_str("the device's address of the board is not configured")
            }
            Self::NoKey => formatter.write_str("the push key cannot be used"),
            Self::NoMessage => formatter.write_str("the message could not be made"),
            Self::NoTls(error) => error.fmt(formatter),
        }
    }
}

/// The last time something was sent to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LastSend {
    pub at: Timestamp,
    pub result: SendResult,
}

#[derive(Debug, Default)]
struct Contact {
    last_send: Option<LastSend>,
    /// Until when the push service takes nothing for the device.
    quiet_until: Option<Instant>,
}

pub(crate) struct PushEngine {
    subscriptions: Arc<SubscriptionStore>,
    keys: Arc<PushKeyStore>,
    sender: Result<Arc<dyn PushSender>, TlsUnavailable>,
    listen: ListenAddresses,
    port: u16,
    away_after: Duration,
    start_presence: StartPresence,
    /// Set once the engine runs.
    presence: OnceLock<PresenceMonitor>,
    clock: Clock,
    /// Held while the boards are read, so that an older reading never follows a newer one.
    decisions: tokio::sync::Mutex<Decisions>,
    contacts: Mutex<HashMap<SubscriptionId, Contact>>,
}

impl PushEngine {
    /// The engine, if `config` has push notifications on. It makes no file and watches nothing
    /// until it is used.
    pub fn open(config: &Config, parts: PushParts) -> Result<Arc<Self>, PushUnavailable> {
        let directory = match &config.push.notifications {
            PushNotifications::On { private_directory } => {
                PrivateDirectory::new(private_directory.clone())
            }
            PushNotifications::Off(reason) => return Err(PushUnavailable::Off(*reason)),
        };
        let subscriptions = SubscriptionStore::open(directory.clone()).inspect_err(|error| {
            tracing::error!("no push notifications are sent: {}", chain(error));
        })?;
        let sender = (parts.sender)();
        if let Err(error) = &sender {
            tracing::error!("no push notifications are sent: {error}");
        }
        Ok(Arc::new(Self {
            subscriptions: Arc::new(subscriptions),
            keys: Arc::new(PushKeyStore::new(directory)),
            sender,
            listen: config.listen.clone(),
            port: config.port,
            away_after: config.push.away_after,
            start_presence: parts.presence,
            presence: OnceLock::new(),
            clock: parts.clock,
            decisions: tokio::sync::Mutex::default(),
            contacts: Mutex::default(),
        }))
    }

    /// Its methods that change something block on the disk.
    pub const fn subscriptions(&self) -> &Arc<SubscriptionStore> {
        &self.subscriptions
    }

    /// The first use of the key blocks on the disk.
    pub const fn keys(&self) -> &Arc<PushKeyStore> {
        &self.keys
    }

    /// Whether the user is at this computer; no signal before the engine runs.
    pub fn presence(&self) -> PresenceReading {
        self.presence.get().map_or(
            PresenceReading {
                presence: Presence::NoSignal,
                signal: None,
            },
            PresenceMonitor::current,
        )
    }

    /// Why nothing can be sent from this computer, if that is so.
    pub fn cannot_send(&self) -> Option<TlsUnavailable> {
        self.sender.as_ref().err().copied()
    }

    pub fn last_send(&self, device: &SubscriptionId) -> Option<LastSend> {
        self.contacts().get(device)?.last_send
    }

    /// Takes in that the page of `device` showed `shown`, so that they are not sent to it.
    ///
    /// The caller must not hold the board lock: the engine takes that lock while it holds
    /// `decisions`, so the two would wait for each other for ever.
    pub async fn mark_shown(&self, device: &SubscriptionId, shown: &[Notice]) {
        self.decisions.lock().await.mark_shown(device, shown);
    }

    /// Whether the board may be opened, and so pushed for, at `origin`.
    pub fn accepts_origin(&self, origin: &str) -> bool {
        self.listen
            .accepts_https_origin(origin.as_bytes(), self.port)
    }

    /// Sends the test notification to `device`, or to every device, wherever the user is.
    pub async fn send_test(
        &self,
        device: Option<&SubscriptionId>,
    ) -> Vec<(SubscriptionId, SendResult)> {
        let others = match device {
            Some(device) => self
                .subscriptions
                .list()
                .into_iter()
                .map(|each| each.id)
                .filter(|id| id != device)
                .collect(),
            None => HashSet::new(),
        };
        self.announce(Announcement::Test, TEST_TEXT, &others).await
    }

    /// Sends `text` at once and once, wherever the user is, to every device but those to
    /// `leave_out`.
    pub async fn announce(
        &self,
        kind: Announcement,
        text: &str,
        leave_out: &HashSet<SubscriptionId>,
    ) -> Vec<(SubscriptionId, SendResult)> {
        let notification = Notification::of_announcement(kind, text);
        let devices = self.subscriptions.list();
        join_all(
            devices
                .into_iter()
                .filter(|device| !leave_out.contains(&device.id))
                .map(|device| self.announce_to(device, &notification)),
        )
        .await
    }

    async fn announce_to(
        &self,
        device: Subscription,
        notification: &Notification,
    ) -> (SubscriptionId, SendResult) {
        let now = Instant::now();
        let result = match self.quiet_until(&device.id).filter(|until| *until > now) {
            Some(until) => SendResult::Answered(Outcome::Wait {
                until: (self.clock)().checked_add(until - now).ok(),
            }),
            None => {
                self.send(&device, notification, notification.lifetime)
                    .await
            }
        };
        (device.id, result)
    }

    /// Sends what is due until `shutdown` is cancelled, which also ends the tries under way.
    pub async fn run(self: Arc<Self>, state: Arc<AppState>, shutdown: CancellationToken) {
        let presence = self
            .presence
            .get_or_init(|| (self.start_presence)(self.away_after));
        tokio::select! {
            () = shutdown.cancelled() => {}
            () = self.keep_sending(&state) => {}
        }
        presence.stop();
    }

    async fn keep_sending(self: &Arc<Self>, state: &Arc<AppState>) {
        // Dropped with this future, which ends the deliveries in it.
        let mut deliveries = JoinSet::new();
        loop {
            for due in self.pass(state).await {
                deliveries.spawn(Arc::clone(self).deliver(Arc::clone(state), due));
            }
            while let Some(ended) = deliveries.try_join_next() {
                if ended.is_err() {
                    tracing::error!("sending a push notification broke off");
                }
            }
            tokio::time::sleep(PASS_INTERVAL).await;
        }
    }

    async fn pass(&self, state: &Arc<AppState>) -> Vec<Due> {
        let mut decisions = self.decisions.lock().await;
        if !self.look(&mut decisions, state).await {
            return Vec::new();
        }
        decisions.take_due(self.is_user_away(), Instant::now())
    }

    /// Takes in what waits on the boards now. Without a device they are not read.
    async fn look(&self, decisions: &mut Decisions, state: &Arc<AppState>) -> bool {
        let devices = self.current_devices();
        let waiting = if devices.is_empty() {
            Ok(Waiting::default())
        } else {
            state.with_lock(waiting).await
        };
        match waiting {
            Ok(waiting) => {
                decisions.observe(&devices, waiting, Instant::now());
                true
            }
            Err(error) => {
                tracing::error!(
                    "cannot look for what to send as push notifications:\n{}",
                    chain(&error)
                );
                false
            }
        }
    }

    /// The devices, with what is held of any other forgotten.
    fn current_devices(&self) -> Vec<Subscription> {
        let mut contacts = self.contacts();
        let devices = self.subscriptions.list();
        contacts.retain(|id, _| devices.iter().any(|device| device.id == *id));
        devices
    }

    /// Without a signal the user counts as away.
    fn is_user_away(&self) -> bool {
        self.presence().presence != Presence::AtHost
    }

    /// Sends what is due to its device, again after a failure, for as long as it still holds.
    async fn deliver(self: Arc<Self>, state: Arc<AppState>, due: Due) {
        let first_try = Instant::now();
        let expires = first_try + Notification::of_notice(&due.notice).lifetime;
        let mut delays = RETRY_DELAYS.into_iter();
        let mut not_before = first_try;
        loop {
            if !self.wait_for_try(&due.device, not_before, expires).await {
                return;
            }
            if Instant::now() > first_try {
                self.look(&mut *self.decisions.lock().await, &state).await;
            }
            let Some((device, notification)) = self.still_to_send(&due).await else {
                return;
            };
            let remaining = expires.saturating_duration_since(Instant::now());
            let result = self.send(&device, &notification, remaining).await;
            if !matches!(
                result,
                SendResult::Answered(Outcome::Wait { .. } | Outcome::Failed(_))
            ) {
                return;
            }
            let Some(delay) = delays.next() else {
                return;
            };
            not_before = Instant::now() + delay;
        }
    }

    /// Waits until `not_before`, and for as long as the push service asked to; `false` when the
    /// message would expire before that.
    async fn wait_for_try(
        &self,
        device: &SubscriptionId,
        not_before: Instant,
        expires: Instant,
    ) -> bool {
        loop {
            let next = self
                .quiet_until(device)
                .map_or(not_before, |until| until.max(not_before));
            if next >= expires {
                return false;
            }
            if next <= Instant::now() {
                return true;
            }
            tokio::time::sleep_until(next).await;
        }
    }

    /// What of `due` is to be sent, and to which device, as things are now.
    async fn still_to_send(&self, due: &Due) -> Option<(Subscription, Notification)> {
        let mut decisions = self.decisions.lock().await;
        let notice = decisions.still_waiting(due)?;
        if !self.is_user_away() {
            decisions.take_back(due);
            return None;
        }
        let device = self
            .subscriptions
            .list()
            .into_iter()
            .find(|device| device.id == due.device)?;
        Some((device, Notification::of_notice(&notice)))
    }

    /// Tries once to send `notification` to `device`, and holds what became of it.
    async fn send(
        &self,
        device: &Subscription,
        notification: &Notification,
        time_to_live: Duration,
    ) -> SendResult {
        let at = (self.clock)();
        let result = self
            .try_to_send(device, notification, time_to_live, at)
            .await;
        if let SendResult::Answered(Outcome::Wait { until: Some(until) }) = result {
            self.keep_quiet(&device.id, until);
        }
        if result != SendResult::Answered(Outcome::Accepted) {
            tracing::warn!(
                "a push notification for device {} was not accepted at {}: {result}",
                device.id,
                device.endpoint.service()
            );
        }
        self.contacts()
            .entry(device.id.clone())
            .or_default()
            .last_send = Some(LastSend { at, result });
        if result == SendResult::Answered(Outcome::Gone) {
            self.remove(device.clone()).await;
        }
        result
    }

    async fn try_to_send(
        &self,
        device: &Subscription,
        notification: &Notification,
        time_to_live: Duration,
        at: Timestamp,
    ) -> SendResult {
        if !self.accepts_origin(&device.origin) {
            return SendResult::OriginNotConfigured;
        }
        let sender = match &self.sender {
            Ok(sender) => Arc::clone(sender),
            Err(error) => return SendResult::NoTls(*error),
        };
        let keys = Arc::clone(&self.keys);
        let device = device.clone();
        let notification = notification.clone();
        let request = tokio::task::spawn_blocking(move || {
            request(&keys, &device, &notification, time_to_live, at)
        })
        .await
        .unwrap_or(Err(SendResult::NoMessage));
        match request {
            Ok(request) => SendResult::Answered(sender::send(sender, request).await),
            Err(result) => result,
        }
    }

    /// Forgets `device`, unless it subscribed anew meanwhile.
    async fn remove(&self, device: Subscription) {
        let subscriptions = Arc::clone(&self.subscriptions);
        let removed = tokio::task::spawn_blocking(move || {
            let is_same = subscriptions
                .find_by_endpoint(device.endpoint.address())
                .is_some_and(|held| held.created_at == device.created_at);
            if is_same {
                subscriptions.remove_by_id(device.id.as_str())?;
            }
            Ok::<_, SubscriptionStoreError>(())
        })
        .await;
        if let Ok(Err(error)) = removed {
            tracing::error!(
                "cannot remove a push subscription that has ended: {}",
                chain(&error)
            );
        }
    }

    fn quiet_until(&self, device: &SubscriptionId) -> Option<Instant> {
        self.contacts().get(device)?.quiet_until
    }

    fn keep_quiet(&self, device: &SubscriptionId, until: Timestamp) {
        let wait = until.duration_since((self.clock)());
        let wait = Duration::try_from(wait)
            .unwrap_or_default()
            .min(LONGEST_WAIT);
        self.contacts()
            .entry(device.clone())
            .or_default()
            .quiet_until = Some(Instant::now() + wait);
    }

    fn contacts(&self) -> MutexGuard<'_, HashMap<SubscriptionId, Contact>> {
        // Each change is of one value, so a panic cannot leave one half done.
        self.contacts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn request(
    keys: &PushKeyStore,
    device: &Subscription,
    notification: &Notification,
    time_to_live: Duration,
    at: Timestamp,
) -> Result<PushRequest, SendResult> {
    let key = keys.key().map_err(|error| {
        tracing::error!("cannot sign a push notification: {}", chain(&error));
        SendResult::NoKey
    })?;
    let body = notification.message(&device.origin);
    let topic = notification.topic();
    let message = Message {
        body: &body,
        time_to_live,
        urgency: notification.urgency,
        topic: topic.as_ref(),
    };
    PushRequest::new(&device.endpoint, &device.keys, &key, message, at)
        .map_err(|_| SendResult::NoMessage)
}

/// What waits on every board and among the deployments, taken as the page is given them.
fn waiting(locked: &mut Locked<'_>) -> Result<Waiting, Error> {
    let mut waiting = Waiting::default();
    let boards = locked.all_boards()?;
    let deploys = serde_json::to_value(handlers::board::deploys(locked, &boards))?;
    for (sid, board) in boards {
        let Ok(board) = board else {
            waiting.unknown.insert(sid);
            continue;
        };
        // Only a live session has notices, and showing the others is the greater part of the work.
        if matches!(locked.store().is_live(&sid), Ok(false)) {
            continue;
        }
        match handlers::board::session(locked, &sid, &board) {
            Ok(session) => waiting.notices.extend(notices(&session)),
            Err(_) => {
                waiting.unknown.insert(sid);
            }
        }
    }
    waiting.notices.extend(notices_of_deploys(&deploys));
    Ok(waiting)
}

#[cfg(test)]
mod tests;
