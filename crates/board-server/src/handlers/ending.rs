//! Ending a controllable session from the board: the request is answered at once, and the session
//! is ended in the background, as `session-board kill` ends it.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;

use board_session_host::end::{self, EndTimings, Podman};
use board_session_host::socket_dir::SessionName;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::controllable::{self, ControllableSession, Refusal};
use crate::ending::{Begun, Outcome};
use crate::error::Error;
use crate::pipeline::remote_text;
use crate::routes::Id;
use crate::state::AppState;

const EVENT: &str = "end_requested";

/// The fields of one `end_requested` event, in the order the event log writes them.
type EventFields = Vec<(&'static str, Value)>;

/// Starts ending the session, or joins the ending already under way, and answers before it is
/// over. A refusal is recorded; a session without a board is not.
pub(crate) async fn end(
    app: Arc<AppState>,
    sid: Id,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    let session = match controllable::resolve(&app, &sid).await {
        Ok(session) => session,
        Err(Refusal::Board(error)) => return Err(error),
        Err(refusal) => {
            record(&app, vec![refused_fields(&sid, remote, &refusal)]).await;
            return Err(refusal.into());
        }
    };
    if app.endings().begin(sid.as_str(), remote) == Begun::Started {
        tokio::spawn(Ending { app, session }.run());
    }
    Ok(json!({"ending": {"state": "ending"}}))
}

/// The ending of one session, which runs without the board-write lock.
struct Ending {
    app: Arc<AppState>,
    session: ControllableSession,
}

impl Ending {
    async fn run(self) {
        let search_path = self.app.config.search_path.as_deref();
        // Looked up now rather than at startup, so that a `podman` installed since is found.
        let podman = Podman::find(search_path);
        let result = end::end_session(
            self.session.directory(),
            self.session.name(),
            EndTimings::default(),
            podman.as_ref(),
        )
        .await;
        let outcome = Outcome::of(result, podman.is_some(), self.session.name());
        if let Some(reason) = outcome.reason() {
            self.warn(reason, podman.is_some());
        }
        let requests =
            self.app
                .endings()
                .finish(self.session.sid().as_str(), &outcome, Instant::now());
        let events = requests
            .into_iter()
            .enumerate()
            .map(|(index, remote)| {
                let joined = index > 0;
                let session = &self.session;
                finished_fields(session.sid(), session.name(), remote, joined, &outcome)
            })
            .collect();
        record(&self.app, events).await;
    }

    #[expect(
        clippy::unnecessary_debug_formatting,
        reason = "the quotes show where the PATH value starts and ends, and the escapes show \
                  what in it is not text"
    )]
    fn warn(&self, reason: &str, podman_found: bool) {
        let name = self.session.name();
        let sid = self.session.sid();
        if podman_found {
            tracing::warn!("cannot end session {name} ({sid}): {reason}");
        } else {
            let searched = match &self.app.config.search_path {
                Some(path) => format!("PATH {path:?}"),
                None => "no PATH".to_owned(),
            };
            tracing::warn!(
                "cannot end session {name} ({sid}): {reason} (podman was not found, searched \
                 {searched})"
            );
        }
    }
}

/// Writes the events off the async workers.
async fn record(app: &Arc<AppState>, events: Vec<EventFields>) {
    if events.is_empty() {
        return;
    }
    let app = Arc::clone(app);
    let written = tokio::task::spawn_blocking(move || {
        let at = Timestamp::now();
        for fields in events {
            app.events().record(at, EVENT, fields);
        }
    })
    .await;
    if let Err(error) = written {
        tracing::warn!("cannot record the requests to end a session: {error}");
    }
}

fn refused_fields(sid: &Id, remote: Option<IpAddr>, refusal: &Refusal) -> EventFields {
    let mut fields = request_fields(sid, None, remote);
    fields.extend([
        ("outcome", "refused".into()),
        ("error", refusal.to_string().into()),
        ("status", refusal.status().as_u16().into()),
    ]);
    fields
}

fn finished_fields(
    sid: &Id,
    name: &SessionName,
    remote: Option<IpAddr>,
    joined: bool,
    outcome: &Outcome,
) -> EventFields {
    let mut fields = request_fields(sid, Some(name), remote);
    fields.push(("outcome", outcome.as_str().into()));
    if let Some(reason) = outcome.reason() {
        fields.push(("error", reason.into()));
    }
    if joined {
        fields.push(("joined", true.into()));
    }
    fields
}

fn request_fields(sid: &Id, name: Option<&SessionName>, remote: Option<IpAddr>) -> EventFields {
    let mut fields = vec![("session", sid.as_str().into())];
    if let Some(name) = name {
        fields.push(("name", name.as_str().into()));
    }
    if let Some(remote) = remote {
        fields.push(("remote", remote_text(remote).into()));
    }
    fields
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use super::*;

    fn id(text: &str) -> Id {
        Id::parse(text).unwrap()
    }

    fn object(fields: EventFields) -> Value {
        let keys: Vec<&str> = fields.iter().map(|(key, _)| *key).collect();
        let object: serde_json::Map<String, Value> = fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
        json!({"keys": keys, "fields": object})
    }

    fn work() -> SessionName {
        "work".parse().unwrap()
    }

    #[test]
    fn a_refusal_records_its_text_and_status_without_a_name() {
        let remote = Some(IpAddr::V6(Ipv6Addr::LOCALHOST));
        assert_eq!(
            object(refused_fields(&id("s"), remote, &Refusal::Ended)),
            json!({
                "keys": ["session", "remote", "outcome", "error", "status"],
                "fields": {
                    "session": "s",
                    "remote": "::1",
                    "outcome": "refused",
                    "error": "this session has ended",
                    "status": 409,
                },
            })
        );
    }

    #[test]
    fn a_failed_ending_records_its_reason() {
        let outcome = Outcome::Failed("no".to_owned());
        let remote = Some(IpAddr::V6("::ffff:192.168.1.20".parse().unwrap()));
        assert_eq!(
            object(finished_fields(&id("s"), &work(), remote, false, &outcome)),
            json!({
                "keys": ["session", "name", "remote", "outcome", "error"],
                "fields": {
                    "session": "s",
                    "name": "work",
                    "remote": "192.168.1.20",
                    "outcome": "failed",
                    "error": "no",
                },
            })
        );
    }

    #[test]
    fn a_joined_request_says_so_and_an_unknown_address_is_left_out() {
        assert_eq!(
            object(finished_fields(
                &id("s"),
                &work(),
                None,
                true,
                &Outcome::Killed
            )),
            json!({
                "keys": ["session", "name", "outcome", "joined"],
                "fields": {
                    "session": "s",
                    "name": "work",
                    "outcome": "killed",
                    "joined": true,
                },
            })
        );
    }
}
