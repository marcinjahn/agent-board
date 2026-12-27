//! The push subscriptions the board holds. A subscription's endpoint and keys together let their
//! holder notify the browser, so all of them are secrets: only the store's file in the private
//! directory holds them, and no `Debug` output or error shows more than the endpoint's host.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use axum::http::Uri;
use axum::http::uri::Scheme;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};
use board_core::time;
use jiff::Timestamp;
use p256::PublicKey;
use p256::elliptic_curve::sec1::ToSec1Point;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::report_switches::ReportSwitches;

/// The push services a subscription may be at. No setting widens this list: the board sends
/// requests to whatever endpoint it holds.
const PUSH_SERVICE_HOSTS: [&str; 2] = ["web.push.apple.com", "fcm.googleapis.com"];
const MAX_ENDPOINT_CHARS: usize = 1000;
pub const MAX_SUBSCRIPTIONS: usize = 8;

const UNCOMPRESSED_POINT_BYTES: usize = 65;
const UNCOMPRESSED_POINT_TAG: u8 = 0x04;
const AUTH_BYTES: usize = 16;
const ID_BYTES: usize = 16;

const FILE_NAME: &str = "push-subscriptions.json";
const FORMAT_VERSION: u64 = 1;

/// Why an endpoint is not taken.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum EndpointError {
    #[error("the endpoint is longer than {MAX_ENDPOINT_CHARS} characters")]
    TooLong,
    #[error("the endpoint is not an address")]
    NotAnAddress,
    #[error("the endpoint is not an https address")]
    NotHttps,
    #[error("the endpoint has a fragment")]
    Fragment,
    #[error("the endpoint has user information")]
    UserInformation,
    #[error("the endpoint names a port")]
    Port,
    #[error("the endpoint is not at a push service the board sends to")]
    OtherHost,
}

/// An https address at one of the push services the board sends to.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    address: String,
    service: &'static str,
}

impl Endpoint {
    pub fn parse(address: &str) -> Result<Self, EndpointError> {
        if address.chars().count() > MAX_ENDPOINT_CHARS {
            return Err(EndpointError::TooLong);
        }
        // `Uri` drops a fragment without a word.
        if address.contains('#') {
            return Err(EndpointError::Fragment);
        }
        let uri: Uri = address.parse().map_err(|_| EndpointError::NotAnAddress)?;
        if uri.scheme() != Some(&Scheme::HTTPS) {
            return Err(EndpointError::NotHttps);
        }
        let authority = uri.authority().ok_or(EndpointError::NotAnAddress)?;
        if authority.as_str().contains('@') {
            return Err(EndpointError::UserInformation);
        }
        if authority.port().is_some() {
            return Err(EndpointError::Port);
        }
        let service = PUSH_SERVICE_HOSTS
            .into_iter()
            .find(|host| authority.as_str() == *host)
            .ok_or(EndpointError::OtherHost)?;
        Ok(Self {
            address: address.to_owned(),
            service,
        })
    }

    /// The whole address, a secret: for sending to it and for nothing that is shown.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The host of the push service, which may be shown.
    pub const fn service(&self) -> &'static str {
        self.service
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Endpoint")
            .field("service", &self.service)
            .finish_non_exhaustive()
    }
}

/// Why a browser's keys are not taken.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeyError {
    #[error("the p256dh key is not an uncompressed point of the P-256 curve in base64url")]
    P256dh,
    #[error("the auth secret is not {AUTH_BYTES} bytes in base64url")]
    Auth,
}

/// The two keys a browser gives with its endpoint, which a message to it is encrypted with.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct BrowserKeys {
    p256dh: PublicKey,
    auth: [u8; AUTH_BYTES],
}

impl BrowserKeys {
    /// The keys from their base64url form without padding, as a browser writes them.
    pub fn parse(p256dh: &str, auth: &str) -> Result<Self, KeyError> {
        let point = URL_SAFE_NO_PAD
            .decode(p256dh)
            .ok()
            .filter(|bytes| {
                bytes.len() == UNCOMPRESSED_POINT_BYTES
                    && bytes.first() == Some(&UNCOMPRESSED_POINT_TAG)
            })
            .ok_or(KeyError::P256dh)?;
        let p256dh = PublicKey::from_sec1_bytes(&point).map_err(|_| KeyError::P256dh)?;
        let auth = URL_SAFE_NO_PAD
            .decode(auth)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(KeyError::Auth)?;
        Ok(Self { p256dh, auth })
    }

    pub const fn p256dh(&self) -> &PublicKey {
        &self.p256dh
    }

    pub const fn auth(&self) -> &[u8; AUTH_BYTES] {
        &self.auth
    }
}

impl fmt::Debug for BrowserKeys {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BrowserKeys")
            .finish_non_exhaustive()
    }
}

/// Which notifications a device asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Switches {
    pub needs_you: bool,
    pub turn_ended: bool,
    pub reports: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            needs_you: true,
            turn_ended: false,
            reports: true,
        }
    }
}

/// The switches a caller names; one it does not name stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SwitchChange {
    pub needs_you: Option<bool>,
    pub turn_ended: Option<bool>,
    pub reports: Option<bool>,
}

impl SwitchChange {
    fn applied_to(self, switches: Switches) -> Switches {
        Switches {
            needs_you: self.needs_you.unwrap_or(switches.needs_you),
            turn_ended: self.turn_ended.unwrap_or(switches.turn_ended),
            reports: self.reports.unwrap_or(switches.reports),
        }
    }
}

/// The family of a subscribed browser, the only thing kept of its user agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Browser {
    Chrome,
    Edge,
    Firefox,
    Safari,
    Unknown,
}

impl Browser {
    pub fn from_user_agent(user_agent: Option<&str>) -> Self {
        let Some(user_agent) = user_agent else {
            return Self::Unknown;
        };
        let names = |marks: &[&str]| marks.iter().any(|mark| user_agent.contains(mark));
        // The order matters: each family's user agent also names the families below it.
        if names(&["Edg/", "EdgA/", "EdgiOS/"]) {
            Self::Edge
        } else if names(&["Firefox/", "FxiOS/"]) {
            Self::Firefox
        } else if names(&["Chrome/", "Chromium/", "CriOS/"]) {
            Self::Chrome
        } else if names(&["Safari/"])
            // A web app on the Home Screen of iOS does not name Safari.
            || (names(&["AppleWebKit/"]) && names(&["iPhone", "iPad"]))
        {
            Self::Safari
        } else {
            Self::Unknown
        }
    }
}

/// What a subscription is known by outside the store. It is random, so it says nothing about the
/// endpoint.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct SubscriptionId(String);

impl SubscriptionId {
    fn random() -> Result<Self, getrandom::Error> {
        let mut bytes = [0; ID_BYTES];
        getrandom::fill(&mut bytes)?;
        Ok(Self(URL_SAFE_NO_PAD.encode(bytes)))
    }

    pub fn parse(text: String) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(&text).ok()?;
        (bytes.len() == ID_BYTES).then_some(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SubscriptionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// What a device subscribes with.
#[derive(Clone)]
pub(crate) struct NewSubscription {
    pub endpoint: Endpoint,
    pub keys: BrowserKeys,
    /// A switch that is not named takes its default.
    pub switches: SwitchChange,
    /// The origin of the page that subscribed.
    pub origin: String,
    pub browser: Browser,
}

impl fmt::Debug for NewSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewSubscription")
            .field("service", &self.endpoint.service())
            .finish_non_exhaustive()
    }
}

/// A subscription the store holds.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Subscription {
    pub id: SubscriptionId,
    pub endpoint: Endpoint,
    pub keys: BrowserKeys,
    pub switches: Switches,
    pub origin: String,
    pub created_at: Timestamp,
    pub browser: Browser,
}

impl fmt::Debug for Subscription {
    // The origin names the machine, so it is left out as well.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Subscription")
            .field("id", &self.id.as_str())
            .field("service", &self.endpoint.service())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SubscriptionStoreError {
    #[error(
        "{MAX_SUBSCRIPTIONS} devices are subscribed already, which is the most the board holds; \
         remove one with `agent-board push remove`"
    )]
    Full,
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    /// The parser's own message is not kept: it can quote what the file holds.
    #[error(
        "{} is not a list of {of} this board can read (line {line}, column {column}); it is left \
         as it is",
        path.display()
    )]
    Unreadable {
        path: PathBuf,
        /// What the file lists.
        of: &'static str,
        line: usize,
        column: usize,
    },
    #[error("{} holds {reason}; it is left as it is", path.display())]
    Refused { path: PathBuf, reason: &'static str },
    #[error("cannot make the id of a subscription: {0}")]
    Random(#[from] getrandom::Error),
    #[error("cannot write the list of push subscriptions: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// What is held of the devices.
#[derive(Clone)]
struct Held {
    /// Each with the switch for reports that `report_switches` has for it.
    subscriptions: Vec<Subscription>,
    report_switches: ReportSwitches,
}

/// The subscriptions, read once from the private directory and written there before a change is
/// answered. Its methods that change something block on the disk.
pub(crate) struct SubscriptionStore {
    directory: PrivateDirectory,
    /// Held over each write, as the directory takes one writer at a time.
    held: Mutex<Held>,
}

impl SubscriptionStore {
    /// The store of the subscriptions in `directory`, which is not made until one is stored.
    pub fn open(directory: PrivateDirectory) -> Result<Self, SubscriptionStoreError> {
        let mut subscriptions = match directory.read(FILE_NAME)? {
            Some(content) => decode(&directory, &content)?,
            None => Vec::new(),
        };
        let mut report_switches = ReportSwitches::read(&directory)?;
        report_switches.retain(|id| subscriptions.iter().any(|each| each.id == *id));
        for subscription in &mut subscriptions {
            if let Some(reports) = report_switches.get(&subscription.id) {
                subscription.switches.reports = reports;
            }
        }
        Ok(Self {
            directory,
            held: Mutex::new(Held {
                subscriptions,
                report_switches,
            }),
        })
    }

    /// Holds `new`. One at an endpoint already held replaces that subscription and keeps its id;
    /// any other is refused once the store is full.
    pub fn store(
        &self,
        new: NewSubscription,
        at: Timestamp,
    ) -> Result<SubscriptionId, SubscriptionStoreError> {
        let mut held = self.lock();
        let mut changed = held.clone();
        let subscriptions = &mut changed.subscriptions;
        let renewed = subscriptions
            .iter()
            .position(|each| each.endpoint.address() == new.endpoint.address());
        let id = match renewed {
            Some(index) => subscriptions[index].id.clone(),
            None if subscriptions.len() >= MAX_SUBSCRIPTIONS => {
                return Err(SubscriptionStoreError::Full);
            }
            None => SubscriptionId::random()?,
        };
        let subscription = Subscription {
            id: id.clone(),
            endpoint: new.endpoint,
            keys: new.keys,
            switches: new.switches.applied_to(Switches::default()),
            origin: new.origin,
            created_at: at,
            browser: new.browser,
        };
        match renewed {
            Some(index) => subscriptions[index] = subscription,
            None => subscriptions.push(subscription),
        }
        changed.report_switches.set(&id, new.switches.reports);
        self.commit(&mut held, changed)?;
        Ok(id)
    }

    pub fn find_by_endpoint(&self, endpoint: &str) -> Option<Subscription> {
        self.lock()
            .subscriptions
            .iter()
            .find(|each| each.endpoint.address() == endpoint)
            .cloned()
    }

    /// The subscription at `endpoint` with `change` made to its switches; `None` when none is
    /// held there.
    pub fn change_switches(
        &self,
        endpoint: &str,
        change: SwitchChange,
    ) -> Result<Option<Subscription>, SubscriptionStoreError> {
        let mut held = self.lock();
        let mut changed = held.clone();
        let Some(subscription) = changed
            .subscriptions
            .iter_mut()
            .find(|each| each.endpoint.address() == endpoint)
        else {
            return Ok(None);
        };
        subscription.switches = change.applied_to(subscription.switches);
        let subscription = subscription.clone();
        if change.reports.is_some() {
            changed
                .report_switches
                .set(&subscription.id, change.reports);
        }
        self.commit(&mut held, changed)?;
        Ok(Some(subscription))
    }

    /// Whether a subscription was held at `endpoint`, and is no longer.
    pub fn remove_by_endpoint(&self, endpoint: &str) -> Result<bool, SubscriptionStoreError> {
        self.remove(|each| each.endpoint.address() == endpoint)
    }

    /// Whether a subscription was held as `id`, and is no longer.
    pub fn remove_by_id(&self, id: &str) -> Result<bool, SubscriptionStoreError> {
        self.remove(|each| each.id.as_str() == id)
    }

    /// Every subscription, the longest held endpoint first.
    pub fn list(&self) -> Vec<Subscription> {
        self.lock().subscriptions.clone()
    }

    fn remove(
        &self,
        removed: impl Fn(&Subscription) -> bool,
    ) -> Result<bool, SubscriptionStoreError> {
        let mut held = self.lock();
        let mut changed = held.clone();
        changed
            .subscriptions
            .retain(|subscription| !removed(subscription));
        if changed.subscriptions.len() == held.subscriptions.len() {
            return Ok(false);
        }
        for gone in held.subscriptions.iter().filter(|each| removed(each)) {
            changed.report_switches.set(&gone.id, None);
        }
        self.commit(&mut held, changed)?;
        Ok(true)
    }

    /// Writes what `changed` changes, to each file only when it is about that file, and only then
    /// takes it for what is held.
    fn commit(&self, held: &mut Held, changed: Held) -> Result<(), SubscriptionStoreError> {
        let subscriptions = encode(&changed.subscriptions)?;
        let subscriptions_change = subscriptions != encode(&held.subscriptions)?;
        let switches_change = changed.report_switches != held.report_switches;
        // The switches go first: one of a device that is not held says nothing, while a device
        // without the switch it asked for would be sent what it does not want.
        if switches_change {
            changed.report_switches.write(&self.directory)?;
        }
        if subscriptions_change && let Err(error) = self.directory.write(FILE_NAME, &subscriptions)
        {
            if switches_change && let Err(error) = held.report_switches.write(&self.directory) {
                tracing::warn!("a refused change of the report switches stays stored: {error}");
            }
            return Err(error.into());
        }
        *held = changed;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        // What is held is only ever replaced whole, so a panic cannot leave it half changed.
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFile {
    version: u64,
    subscriptions: Vec<StoredSubscription>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredSubscription {
    id: String,
    endpoint: String,
    p256dh: String,
    auth: String,
    needs_you: bool,
    turn_ended: bool,
    origin: String,
    created_at: String,
    browser: Browser,
}

impl From<&Subscription> for StoredSubscription {
    fn from(subscription: &Subscription) -> Self {
        let point = subscription.keys.p256dh().to_sec1_point(false);
        Self {
            id: subscription.id.as_str().to_owned(),
            endpoint: subscription.endpoint.address().to_owned(),
            p256dh: URL_SAFE_NO_PAD.encode(point.as_bytes()),
            auth: URL_SAFE_NO_PAD.encode(subscription.keys.auth()),
            needs_you: subscription.switches.needs_you,
            turn_ended: subscription.switches.turn_ended,
            origin: subscription.origin.clone(),
            created_at: time::format_millis(subscription.created_at),
            browser: subscription.browser,
        }
    }
}

impl StoredSubscription {
    /// The subscription of this record, or what is wrong with it, without any of its values.
    fn into_subscription(self) -> Result<Subscription, &'static str> {
        Ok(Subscription {
            id: SubscriptionId::parse(self.id).ok_or("an id that is none")?,
            endpoint: Endpoint::parse(&self.endpoint)
                .map_err(|_| "an endpoint that is not accepted")?,
            keys: BrowserKeys::parse(&self.p256dh, &self.auth)
                .map_err(|_| "a browser key that is not accepted")?,
            switches: Switches {
                needs_you: self.needs_you,
                turn_ended: self.turn_ended,
                ..Switches::default()
            },
            origin: self.origin,
            created_at: time::parse(&self.created_at).map_err(|_| "a time that is none")?,
            browser: self.browser,
        })
    }
}

fn encode(subscriptions: &[Subscription]) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec_pretty(&StoredFile {
        version: FORMAT_VERSION,
        subscriptions: subscriptions.iter().map(StoredSubscription::from).collect(),
    })
}

/// The content of the file at `path`, which is a list `of` something.
pub(super) fn parse_stored<T: DeserializeOwned>(
    path: &Path,
    of: &'static str,
    content: &[u8],
) -> Result<T, SubscriptionStoreError> {
    serde_json::from_slice(content).map_err(|error| SubscriptionStoreError::Unreadable {
        path: path.to_owned(),
        of,
        line: error.line(),
        column: error.column(),
    })
}

fn decode(
    directory: &PrivateDirectory,
    content: &[u8],
) -> Result<Vec<Subscription>, SubscriptionStoreError> {
    let path = directory.path().join(FILE_NAME);
    let file: StoredFile = parse_stored(&path, "push subscriptions", content)?;
    let refused = |reason: &'static str| SubscriptionStoreError::Refused {
        path: path.clone(),
        reason,
    };
    if file.version != FORMAT_VERSION {
        return Err(refused("a format version this board does not read"));
    }
    if file.subscriptions.len() > MAX_SUBSCRIPTIONS {
        return Err(refused("more subscriptions than the board takes"));
    }
    file.subscriptions
        .into_iter()
        .map(|stored| stored.into_subscription().map_err(refused))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    use tempfile::TempDir;

    use super::*;

    /// The generator of P-256, a point everybody knows.
    const POINT: &str = concat!(
        "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    );
    const AUTH: [u8; AUTH_BYTES] = [7; AUTH_BYTES];
    const ORIGIN: &str = "https://mypc.tail1234.ts.net";

    fn point() -> Vec<u8> {
        (0..POINT.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&POINT[at..at + 2], 16).expect("hex"))
            .collect()
    }

    fn encoded(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    fn address(device: usize) -> String {
        format!("https://web.push.apple.com/secret-token-{device}")
    }

    fn device(device: usize) -> NewSubscription {
        NewSubscription {
            endpoint: Endpoint::parse(&address(device)).expect("endpoint"),
            keys: BrowserKeys::parse(&encoded(&point()), &encoded(&AUTH)).expect("keys"),
            switches: SwitchChange::default(),
            origin: ORIGIN.to_owned(),
            browser: Browser::Safari,
        }
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).expect("time")
    }

    fn private() -> (TempDir, PrivateDirectory) {
        let root = tempfile::tempdir().expect("temporary directory");
        let directory = PrivateDirectory::new(root.path().join("private"));
        (root, directory)
    }

    fn open(directory: &PrivateDirectory) -> SubscriptionStore {
        SubscriptionStore::open(directory.clone()).expect("opened")
    }

    fn full(store: &SubscriptionStore) -> Vec<SubscriptionId> {
        (0..MAX_SUBSCRIPTIONS)
            .map(|number| store.store(device(number), at(0)).expect("stored"))
            .collect()
    }

    #[test]
    fn an_endpoint_of_either_push_service_is_taken() {
        for service in PUSH_SERVICE_HOSTS {
            let address = format!("https://{service}/send/abc:def?x=1");

            let endpoint = Endpoint::parse(&address).expect("taken");

            assert_eq!(endpoint.service(), service);
            assert_eq!(endpoint.address(), address);
        }
    }

    #[test]
    fn any_other_endpoint_is_refused() {
        let too_long = format!("https://fcm.googleapis.com/{}", "a".repeat(1000));
        let cases = [
            ("http://fcm.googleapis.com/a", EndpointError::NotHttps),
            ("https://push.board.lan/a", EndpointError::OtherHost),
            (
                "https://web.push.apple.com.example.com/a",
                EndpointError::OtherHost,
            ),
            (
                "https://x@fcm.googleapis.com/a",
                EndpointError::UserInformation,
            ),
            ("https://fcm.googleapis.com:8443/a", EndpointError::Port),
            ("https://fcm.googleapis.com:443/a", EndpointError::Port),
            ("https://fcm.googleapis.com/a#b", EndpointError::Fragment),
            ("https://FCM.googleapis.com/a", EndpointError::OtherHost),
            ("https://web.push.Apple.com/a", EndpointError::OtherHost),
            ("fcm.googleapis.com/a", EndpointError::NotAnAddress),
            (too_long.as_str(), EndpointError::TooLong),
        ];
        for (address, refusal) in cases {
            assert_eq!(Endpoint::parse(address), Err(refusal), "{address}");
        }
    }

    #[test]
    fn an_endpoint_of_the_greatest_length_is_taken() {
        let start = "https://fcm.googleapis.com/";
        let address = format!("{start}{}", "a".repeat(MAX_ENDPOINT_CHARS - start.len()));

        assert!(Endpoint::parse(&address).is_ok());
    }

    #[test]
    fn keys_that_are_no_point_and_secret_of_their_size_are_refused() {
        let good_point = encoded(&point());
        let good_auth = encoded(&AUTH);
        let mut off_curve = point();
        off_curve[64] ^= 1;
        let mut compressed = point()[..33].to_vec();
        compressed[0] = 0x03;
        let mut hybrid = point();
        hybrid[0] = 0x07;
        for bad in [
            off_curve,
            compressed,
            hybrid,
            point()[..64].to_vec(),
            vec![],
        ] {
            assert_eq!(
                BrowserKeys::parse(&encoded(&bad), &good_auth),
                Err(KeyError::P256dh)
            );
        }
        assert_eq!(
            BrowserKeys::parse("not base64!", &good_auth),
            Err(KeyError::P256dh)
        );
        for bad in [encoded(&[7; 15]), encoded(&[7; 17]), "!".to_owned()] {
            assert_eq!(BrowserKeys::parse(&good_point, &bad), Err(KeyError::Auth));
        }
    }

    #[test]
    fn a_device_asks_for_what_needs_the_user_and_for_reports_unless_it_says_otherwise() {
        let (_root, directory) = private();
        let store = open(&directory);

        store.store(device(1), at(0)).expect("stored");
        let mut told = device(2);
        told.switches = SwitchChange {
            needs_you: Some(false),
            turn_ended: Some(true),
            reports: Some(false),
        };
        store.store(told, at(0)).expect("stored");

        let switches: Vec<_> = store.list().iter().map(|held| held.switches).collect();
        assert_eq!(
            switches,
            [
                Switches {
                    needs_you: true,
                    turn_ended: false,
                    reports: true,
                },
                Switches {
                    needs_you: false,
                    turn_ended: true,
                    reports: false,
                },
            ]
        );
    }

    #[test]
    fn a_change_of_one_switch_leaves_the_others() {
        let (_root, directory) = private();
        let store = open(&directory);
        store.store(device(1), at(0)).expect("stored");
        let change = SwitchChange {
            turn_ended: Some(true),
            ..SwitchChange::default()
        };

        let changed = store
            .change_switches(&address(1), change)
            .expect("changed")
            .expect("held");

        let switches = Switches {
            needs_you: true,
            turn_ended: true,
            reports: true,
        };
        assert_eq!(changed.switches, switches);
        assert_eq!(
            open(&directory).find_by_endpoint(&address(1)),
            Some(changed)
        );
        assert_eq!(
            store.change_switches(&address(2), change).expect("asked"),
            None
        );
    }

    #[test]
    fn an_endpoint_stored_again_replaces_its_subscription_and_keeps_its_id() {
        let (_root, directory) = private();
        let store = open(&directory);
        let first = store.store(device(1), at(0)).expect("stored");

        let mut again = device(1);
        again.browser = Browser::Chrome;
        let second = store.store(again, at(60)).expect("stored again");

        assert_eq!(second, first);
        let held = store.list();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].browser, Browser::Chrome);
        assert_eq!(held[0].created_at, at(60));
    }

    #[test]
    fn a_ninth_device_is_refused_and_none_makes_room_for_it() {
        let (_root, directory) = private();
        let store = open(&directory);
        let ids = full(&store);
        let before = directory.read(FILE_NAME).expect("read");

        let error = store.store(device(8), at(1)).expect_err("refused");

        assert!(matches!(error, SubscriptionStoreError::Full), "{error}");
        assert!(error.to_string().contains("agent-board push remove"));
        let held: Vec<_> = store.list().into_iter().map(|held| held.id).collect();
        assert_eq!(held, ids);
        assert_eq!(directory.read(FILE_NAME).expect("read"), before);
    }

    #[test]
    fn a_held_endpoint_is_stored_again_when_the_store_is_full() {
        let (_root, directory) = private();
        let store = open(&directory);
        let ids = full(&store);

        let id = store.store(device(3), at(1)).expect("stored again");

        assert_eq!(id, ids[3]);
        assert_eq!(store.list().len(), MAX_SUBSCRIPTIONS);
    }

    #[test]
    fn a_subscription_is_removed_by_its_endpoint_or_its_id() {
        let (_root, directory) = private();
        let store = open(&directory);
        store.store(device(1), at(0)).expect("stored");
        let second = store.store(device(2), at(0)).expect("stored");

        assert!(store.remove_by_endpoint(&address(1)).expect("removed"));
        assert!(!store.remove_by_endpoint(&address(1)).expect("asked"));
        assert!(store.remove_by_id(second.as_str()).expect("removed"));
        assert!(!store.remove_by_id(second.as_str()).expect("asked"));
        assert_eq!(open(&directory).list(), []);
    }

    #[test]
    fn a_new_store_reads_back_what_was_stored() {
        let (_root, directory) = private();
        let store = open(&directory);
        let id = store.store(device(1), at(1_800_000_000)).expect("stored");
        store.store(device(2), at(1_800_000_001)).expect("stored");

        let reopened = open(&directory);

        assert_eq!(reopened.list(), store.list());
        assert_eq!(reopened.list()[0].id, id);
    }

    #[test]
    fn opening_and_asking_make_nothing() {
        let (_root, directory) = private();
        let store = open(&directory);

        assert_eq!(store.find_by_endpoint(&address(1)), None);
        assert!(!store.remove_by_endpoint(&address(1)).expect("asked"));
        assert!(!directory.path().exists());
    }

    #[test]
    fn a_failed_write_changes_nothing_that_is_held() {
        let (_root, directory) = private();
        let store = open(&directory);
        fs::write(directory.path(), "in the way").expect("a file");

        store.store(device(1), at(0)).expect_err("not written");

        assert_eq!(store.list(), []);
    }

    /// The list of subscriptions as it has been since before the switch for reports.
    fn list_of(id: &str) -> String {
        format!(
            r#"{{
  "version": 1,
  "subscriptions": [
    {{
      "id": "{id}",
      "endpoint": "{}",
      "p256dh": "{}",
      "auth": "{}",
      "needsYou": true,
      "turnEnded": false,
      "origin": "{ORIGIN}",
      "createdAt": "2026-01-02T03:04:05.000Z",
      "browser": "safari"
    }}
  ]
}}"#,
            address(1),
            encoded(&point()),
            encoded(&AUTH),
        )
    }

    const ID: &str = "AAAAAAAAAAAAAAAAAAAAAA";
    const REPORT_SWITCHES: &str = "report-notifications.json";

    /// A directory with a list of one subscription, [`ID`], and nothing on reports.
    fn private_with_a_list() -> (TempDir, PrivateDirectory) {
        let (root, directory) = private();
        directory
            .write(FILE_NAME, list_of(ID).as_bytes())
            .expect("written");
        (root, directory)
    }

    fn reports(on: bool) -> SwitchChange {
        SwitchChange {
            reports: Some(on),
            ..SwitchChange::default()
        }
    }

    fn stored_text(directory: &PrivateDirectory, name: &str) -> Option<String> {
        let content = directory.read(name).expect("read")?;
        Some(String::from_utf8(content).expect("text"))
    }

    #[test]
    fn a_device_without_an_entry_is_told_of_reports() {
        let (_root, directory) = private_with_a_list();

        let held = open(&directory).list();

        assert_eq!(held.len(), 1);
        assert_eq!(held[0].switches, Switches::default());
        assert_eq!(stored_text(&directory, REPORT_SWITCHES), None);
    }

    #[test]
    fn the_switch_for_reports_is_stored_beside_the_list_and_leaves_it_unchanged() {
        let (_root, directory) = private_with_a_list();
        let store = open(&directory);

        for on in [false, true] {
            store
                .change_switches(&address(1), reports(on))
                .expect("changed")
                .expect("held");

            assert_eq!(open(&directory).list()[0].switches.reports, on);
            let switches = stored_text(&directory, REPORT_SWITCHES).expect("stored");
            assert!(switches.contains(ID), "{switches}");
            assert_eq!(stored_text(&directory, FILE_NAME), Some(list_of(ID)));
        }
    }

    #[test]
    fn a_change_of_another_switch_keeps_the_list_in_its_format() {
        let (_root, directory) = private_with_a_list();
        let turn_ended = SwitchChange {
            turn_ended: Some(true),
            ..SwitchChange::default()
        };

        open(&directory)
            .change_switches(&address(1), turn_ended)
            .expect("changed")
            .expect("held");

        let changed = list_of(ID).replace(r#""turnEnded": false"#, r#""turnEnded": true"#);
        assert_eq!(stored_text(&directory, FILE_NAME), Some(changed));
        assert_eq!(stored_text(&directory, REPORT_SWITCHES), None);
    }

    #[test]
    fn a_switch_for_reports_goes_with_its_subscription() {
        type Removal = fn(&SubscriptionStore) -> Result<bool, SubscriptionStoreError>;
        let removals: [Removal; 2] = [
            |store| store.remove_by_endpoint(&address(1)),
            |store| store.remove_by_id(ID),
        ];
        for remove in removals {
            let (_root, directory) = private_with_a_list();
            let store = open(&directory);
            store
                .change_switches(&address(1), reports(false))
                .expect("changed");

            assert!(remove(&store).expect("removed"));

            let switches = stored_text(&directory, REPORT_SWITCHES).expect("stored");
            assert!(!switches.contains(ID), "{switches}");
        }
    }

    #[test]
    fn a_device_that_subscribes_again_without_naming_the_switch_is_told_of_reports() {
        let (_root, directory) = private_with_a_list();
        let store = open(&directory);
        store
            .change_switches(&address(1), reports(false))
            .expect("changed");

        store.store(device(1), at(0)).expect("stored again");

        assert!(store.list()[0].switches.reports);
        assert!(open(&directory).list()[0].switches.reports);
    }

    #[test]
    fn a_switch_of_a_subscription_that_is_gone_is_dropped_when_the_store_opens() {
        const GONE: &str = "AQEBAQEBAQEBAQEBAQEBAQ";
        let (_root, directory) = private_with_a_list();
        let switches = format!(r#"{{"version":1,"switches":[{{"id":"{GONE}","reports":false}}]}}"#);
        directory
            .write(REPORT_SWITCHES, switches.as_bytes())
            .expect("written");

        let store = open(&directory);
        store
            .change_switches(&address(1), reports(false))
            .expect("changed");

        let switches = stored_text(&directory, REPORT_SWITCHES).expect("stored");
        assert!(switches.contains(ID), "{switches}");
        assert!(!switches.contains(GONE), "{switches}");
    }

    #[test]
    fn a_change_that_either_file_refuses_changes_nothing() {
        let both = SwitchChange {
            turn_ended: Some(true),
            ..reports(false)
        };
        for in_the_way in [FILE_NAME, REPORT_SWITCHES] {
            let (_root, directory) = private_with_a_list();
            let store = open(&directory);
            let before = store.list();
            let file = directory.path().join(in_the_way);
            if file.exists() {
                fs::remove_file(&file).expect("removed");
            }
            fs::create_dir(&file).expect("a directory");

            store
                .change_switches(&address(1), both)
                .expect_err("not written");

            assert_eq!(store.list(), before);
            if in_the_way == FILE_NAME {
                let switches = stored_text(&directory, REPORT_SWITCHES).expect("stored");
                assert!(!switches.contains(ID), "{switches}");
            } else {
                assert_eq!(stored_text(&directory, FILE_NAME), Some(list_of(ID)));
            }
        }
    }

    #[test]
    fn a_damaged_file_is_reported_without_its_content_and_left_as_it_is() {
        let damaged = [
            "half a fi",
            r#"{"version":1,"subscriptions":"secret-token"}"#,
            r#"{"version":1,"subscriptions":[],"secret-token":1}"#,
            r#"{"version":2,"subscriptions":[]}"#,
            concat!(
                r#"{"version":1,"subscriptions":[{"id":"AAAAAAAAAAAAAAAAAAAAAA","#,
                r#""endpoint":"https://board.lan/secret-token","p256dh":"","auth":"","#,
                r#""needsYou":true,"turnEnded":false,"origin":"","createdAt":"","#,
                r#""browser":"safari"}]}"#,
            ),
        ];
        for content in damaged {
            let (_root, directory) = private();
            directory
                .write(FILE_NAME, content.as_bytes())
                .expect("written");

            let error = SubscriptionStore::open(directory.clone())
                .err()
                .expect("refused");

            let shown = format!("{error} {error:?}");
            assert!(!shown.contains("secret-token"), "{shown}");
            assert_eq!(
                directory.read(FILE_NAME).expect("read"),
                Some(content.as_bytes().to_vec())
            );
        }
    }

    #[test]
    fn the_file_is_the_users_alone() {
        let (_root, directory) = private();
        open(&directory).store(device(1), at(0)).expect("stored");

        let metadata = fs::metadata(directory.path().join(FILE_NAME)).expect("metadata");

        assert_eq!(metadata.mode() & 0o7777, 0o600);
    }

    #[test]
    fn debug_shows_no_more_than_the_service_and_the_id() {
        let (_root, directory) = private();
        let store = open(&directory);
        let id = store.store(device(1), at(0)).expect("stored");
        let held = store.list().remove(0);

        let shown = format!("{held:?} {:?} {:?}", held.endpoint, held.keys);
        let new = format!("{:?}", device(1));

        assert!(shown.contains(id.as_str()));
        assert!(shown.contains("web.push.apple.com"));
        for text in [shown, new] {
            assert!(!text.contains("secret-token"), "{text}");
            assert!(!text.contains(&encoded(&point())), "{text}");
            assert!(!text.contains(&encoded(&AUTH)), "{text}");
        }
    }

    #[test]
    fn an_id_is_random_bytes_in_base64url() {
        let first = SubscriptionId::random().expect("id");
        let second = SubscriptionId::random().expect("id");

        assert_ne!(first, second);
        assert_eq!(SubscriptionId::parse(first.to_string()), Some(first));
    }

    #[test]
    fn only_the_family_of_a_user_agent_is_told() {
        let cases = [
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 \
                 (KHTML, like Gecko) Mobile/15E148",
                Browser::Safari,
            ),
            (
                "Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                 Version/18.0 Safari/605.1.15",
                Browser::Safari,
            ),
            (
                "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/130.0 Mobile Safari/537.36",
                Browser::Chrome,
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/130.0 Safari/537.36 Edg/130.0",
                Browser::Edge,
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0",
                Browser::Firefox,
            ),
            ("curl/8.0", Browser::Unknown),
        ];
        for (user_agent, family) in cases {
            assert_eq!(
                Browser::from_user_agent(Some(user_agent)),
                family,
                "{user_agent}"
            );
        }
        assert_eq!(Browser::from_user_agent(None), Browser::Unknown);
    }
}
