//! Subscribing a device to push notifications and managing the subscriptions. An endpoint is a
//! secret: it is only ever taken from a body, and no reply, error or log holds it.

use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;

use axum::http::header::{HOST, ORIGIN, USER_AGENT};
use axum::http::{HeaderMap, HeaderName, StatusCode};
use board_core::board::Fields;
use board_core::time::format_millis;
use board_desktop::presence::Presence;
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::caller::Caller;
use crate::error::Error;
use crate::push::engine::{PushEngine, PushUnavailable, SendResult};
use crate::push::sender::Outcome;
use crate::push::subscriptions::{
    Browser, BrowserKeys, Endpoint, NewSubscription, Subscription, SubscriptionStore, SwitchChange,
};
use crate::state::AppState;

/// Why the device that asks cannot be subscribed.
#[derive(Debug, thiserror::Error)]
enum Refusal {
    #[error(
        "this computer cannot be subscribed: open the board on the device that is to be notified"
    )]
    ThisMachine,
    #[error("this browser runs on the board's own computer, which cannot be subscribed")]
    ForwardedFromThisMachine,
    #[error("the X-Forwarded-For header cannot be read, so this device cannot be subscribed")]
    UnreadableForwarding,
    #[error("open the board at its https address to subscribe this device")]
    Origin,
    #[error("the page's Origin is not at the name the request was sent to")]
    OtherName,
}

impl From<Refusal> for Error {
    fn from(refusal: Refusal) -> Self {
        Self::rejected(StatusCode::FORBIDDEN, refusal.to_string())
    }
}

/// Whether push notifications are on, and whether the device that asks can subscribe. The first
/// request with push on makes the key pair.
pub(crate) async fn get(
    app: Arc<AppState>,
    headers: &HeaderMap,
    caller: Caller,
) -> Result<Value, Error> {
    let engine = match &app.push {
        Ok(engine) => engine,
        Err(unavailable) => {
            return Ok(json!({
                "on": false,
                "reason": unavailable.reason(),
                "maySubscribe": false,
                "reasonNot": off(unavailable),
            }));
        }
    };
    let keys = Arc::clone(engine.keys());
    let key = tokio::task::spawn_blocking(move || keys.key()).await??;
    // A browser sends no `Origin` with a GET of its own page, so the page is then taken to be at
    // the https address of the `Host`.
    let origin = if headers.contains_key(ORIGIN) {
        single(headers, &ORIGIN).map(str::to_owned)
    } else {
        single(headers, &HOST).map(|host| format!("https://{host}"))
    };
    let mut reply = json!({"on": true, "publicKey": key.public()});
    match admit(engine, &caller, origin.as_deref(), single(headers, &HOST)) {
        Ok(_) => reply["maySubscribe"] = true.into(),
        Err(refusal) => {
            reply["maySubscribe"] = false.into();
            reply["reasonNot"] = refusal.to_string().into();
        }
    }
    Ok(reply)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubscribeRequest {
    endpoint: String,
    keys: RequestKeys,
    needs_you: Option<bool>,
    turn_ended: Option<bool>,
    reports: Option<bool>,
}

#[derive(Deserialize)]
struct RequestKeys {
    p256dh: String,
    auth: String,
}

pub(crate) async fn subscribe(
    app: Arc<AppState>,
    input: Fields,
    headers: &HeaderMap,
    caller: Caller,
) -> Result<Value, Error> {
    let engine = running(&app)?;
    let origin = admit(
        engine,
        &caller,
        single(headers, &ORIGIN),
        single(headers, &HOST),
    )?
    .to_owned();
    let request: SubscribeRequest = read(
        input,
        "not a push subscription: send endpoint, and keys with p256dh and auth",
    )?;
    let new = NewSubscription {
        endpoint: Endpoint::parse(&request.endpoint)
            .map_err(|error| Error::bad_request(error.to_string()))?,
        keys: BrowserKeys::parse(&request.keys.p256dh, &request.keys.auth)
            .map_err(|error| Error::bad_request(error.to_string()))?,
        switches: SwitchChange {
            needs_you: request.needs_you,
            turn_ended: request.turn_ended,
            reports: request.reports,
        },
        origin,
        browser: Browser::from_user_agent(single(headers, &USER_AGENT)),
    };
    let store = Arc::clone(engine.subscriptions());
    let id = tokio::task::spawn_blocking(move || store.store(new, Timestamp::now())).await??;
    Ok(json!({"id": id.as_str()}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EndpointRequest {
    endpoint: String,
    needs_you: Option<bool>,
    turn_ended: Option<bool>,
    reports: Option<bool>,
}

const NOT_AN_ENDPOINT_REQUEST: &str = "send the endpoint as text, and any switch as true or false";

/// Whether the endpoint is held, with its switches changed to those the request names.
pub(crate) async fn check(app: Arc<AppState>, input: Fields) -> Result<Value, Error> {
    let request: EndpointRequest = read(input, NOT_AN_ENDPOINT_REQUEST)?;
    let change = SwitchChange {
        needs_you: request.needs_you,
        turn_ended: request.turn_ended,
        reports: request.reports,
    };
    let held = tokio::task::spawn_blocking(move || -> Result<Option<Subscription>, Error> {
        let Some(store) = stored(&app)? else {
            return Ok(None);
        };
        Ok(if change == SwitchChange::default() {
            store.find_by_endpoint(&request.endpoint)
        } else {
            store.change_switches(&request.endpoint, change)?
        })
    })
    .await??;
    Ok(held.map_or_else(
        || json!({"held": false}),
        |subscription| {
            json!({
                "held": true,
                "id": subscription.id.as_str(),
                "needsYou": subscription.switches.needs_you,
                "turnEnded": subscription.switches.turn_ended,
                "reports": subscription.switches.reports,
            })
        },
    ))
}

/// Ends the subscription at the endpoint. The reply does not tell whether there was one.
pub(crate) async fn forget(app: Arc<AppState>, input: Fields) -> Result<Value, Error> {
    let request: EndpointRequest = read(input, NOT_AN_ENDPOINT_REQUEST)?;
    tokio::task::spawn_blocking(move || -> Result<(), Error> {
        if let Some(store) = stored(&app)? {
            store.remove_by_endpoint(&request.endpoint)?;
        }
        Ok(())
    })
    .await??;
    Ok(json!({}))
}

/// The state of push notifications and every subscription, for this machine.
pub(crate) async fn host(app: Arc<AppState>, caller: Caller) -> Result<Value, Error> {
    on_this_machine(&caller)?;
    tokio::task::spawn_blocking(move || host_state(&app)).await?
}

fn host_state(app: &AppState) -> Result<Value, Error> {
    let engine = app.push.as_ref().ok();
    let reading = engine.map(|engine| engine.presence());
    let presence = reading.and_then(|reading| match reading.presence {
        Presence::AtHost => Some("at the host"),
        Presence::Away => Some("away"),
        Presence::NoSignal => None,
    });
    let subscriptions: Option<Vec<Value>> = match &app.push {
        // The list cannot be read, which the reason says.
        Err(PushUnavailable::Subscriptions(_)) => None,
        _ => Some(
            stored(app)?
                .map_or_default(|store| store.list())
                .iter()
                .map(|subscription| listed(subscription, engine.map(Arc::as_ref)))
                .collect(),
        ),
    };
    let mut reply = json!({
        "on": engine.is_some(),
        "presence": presence,
        "signal": reading.and_then(|reading| reading.signal),
        "awayAfterSeconds": app.config.push.away_after.as_secs(),
        "subscriptions": subscriptions,
    });
    match &app.push {
        Ok(engine) => {
            let cannot_send = engine.cannot_send();
            reply["canSend"] = cannot_send.is_none().into();
            if let Some(reason) = cannot_send {
                reply["cannotSendReason"] = reason.to_string().into();
            }
        }
        Err(unavailable) => reply["reason"] = unavailable.reason().into(),
    }
    Ok(reply)
}

fn listed(subscription: &Subscription, engine: Option<&PushEngine>) -> Value {
    let last_send = engine
        .and_then(|engine| engine.last_send(&subscription.id))
        .map(|last| json!({"at": format_millis(last.at), "result": last.result.to_string()}));
    json!({
        "id": subscription.id.as_str(),
        "service": subscription.endpoint.service(),
        "browser": subscription.browser,
        "origin": subscription.origin,
        "createdAt": format_millis(subscription.created_at),
        "needsYou": subscription.switches.needs_you,
        "turnEnded": subscription.switches.turn_ended,
        "reports": subscription.switches.reports,
        "lastSend": last_send,
    })
}

#[derive(Deserialize)]
struct RemoveRequest {
    id: String,
}

pub(crate) async fn remove(
    app: Arc<AppState>,
    input: Fields,
    caller: Caller,
) -> Result<Value, Error> {
    on_this_machine(&caller)?;
    let request: RemoveRequest = read(input, "send the id of the subscription")?;
    tokio::task::spawn_blocking(move || -> Result<Value, Error> {
        let removed = match stored(&app)? {
            Some(store) => store.remove_by_id(&request.id)?,
            None => false,
        };
        if removed {
            Ok(json!({"id": request.id}))
        } else {
            Err(unknown_id())
        }
    })
    .await?
}

#[derive(Deserialize)]
struct TestRequest {
    id: Option<String>,
}

/// Sends the test notification to the subscription named, or to every one, once.
pub(crate) async fn test(
    app: Arc<AppState>,
    input: Fields,
    caller: Caller,
) -> Result<Value, Error> {
    on_this_machine(&caller)?;
    let request: TestRequest = read(input, "send the id of a subscription as text, or nothing")?;
    let engine = running(&app)?;
    let device = match request.id {
        Some(id) => Some(
            engine
                .subscriptions()
                .list()
                .into_iter()
                .find(|each| each.id.as_str() == id)
                .ok_or_else(unknown_id)?
                .id,
        ),
        None => None,
    };
    let results: Vec<Value> = engine
        .send_test(device.as_ref())
        .await
        .into_iter()
        .map(|(id, result)| {
            json!({
                "id": id.as_str(),
                "accepted": result == SendResult::Answered(Outcome::Accepted),
                "result": result.to_string(),
            })
        })
        .collect();
    Ok(json!({"results": results}))
}

fn on_this_machine(caller: &Caller) -> Result<(), Error> {
    if caller.is_this_machine() {
        Ok(())
    } else {
        Err(Error::forbidden(
            "push subscriptions are managed only on this machine",
        ))
    }
}

fn unknown_id() -> Error {
    Error::not_found("no push subscription has this id")
}

/// The sentence for what needs push notifications while they are off.
fn off(unavailable: &PushUnavailable) -> String {
    format!("push notifications are off: {}", unavailable.reason())
}

fn running(app: &AppState) -> Result<&Arc<PushEngine>, Error> {
    app.push
        .as_ref()
        .map_err(|unavailable| Error::conflict(off(unavailable)))
}

/// The subscriptions the board holds, with push notifications on or off; `None` when this board
/// may read none. Blocks on the disk.
fn stored(app: &AppState) -> Result<Option<Arc<SubscriptionStore>>, Error> {
    match &app.push {
        Ok(engine) => Ok(Some(Arc::clone(engine.subscriptions()))),
        Err(PushUnavailable::Off(_)) => Ok(app.kept_subscriptions.open()?),
        Err(unavailable @ PushUnavailable::Subscriptions(_)) => {
            Err(Error::conflict(off(unavailable)))
        }
    }
}

/// The origin to subscribe the sender of a request at, or why it cannot be subscribed. The
/// forwarding header only ever refuses.
fn admit<'a>(
    engine: &PushEngine,
    caller: &Caller,
    origin: Option<&'a str>,
    host: Option<&str>,
) -> Result<&'a str, Refusal> {
    if caller.is_this_machine() {
        return Err(Refusal::ThisMachine);
    }
    for address in caller.forwarded_for() {
        match address {
            None => return Err(Refusal::UnreadableForwarding),
            Some(address) if is_own_address(*address) => {
                return Err(Refusal::ForwardedFromThisMachine);
            }
            Some(_) => {}
        }
    }
    let origin = origin
        .filter(|origin| engine.accepts_origin(origin))
        .ok_or(Refusal::Origin)?;
    let authority = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    if host.is_some_and(|host| name_of(host).eq_ignore_ascii_case(name_of(authority))) {
        Ok(origin)
    } else {
        Err(Refusal::OtherName)
    }
}

/// The name in an authority whose name is no IPv6 address.
fn name_of(authority: &str) -> &str {
    authority
        .rsplit_once(':')
        .map_or(authority, |(name, _)| name)
}

/// Only an address of this machine can be bound to.
fn is_own_address(address: IpAddr) -> bool {
    let address = address.to_canonical();
    address.is_loopback() || UdpSocket::bind((address, 0)).is_ok()
}

/// The value of a header that is there exactly once, as text.
fn single<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

/// The request in `input`. The parser's own message is not passed on: it can quote what was sent.
fn read<T: DeserializeOwned>(input: Fields, refused: &'static str) -> Result<T, Error> {
    T::deserialize(Value::Object(input)).map_err(|_| Error::bad_request(refused))
}
