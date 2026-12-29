//! Ending a controllable session or a starting session from the board: the request is answered at
//! once, and the session is ended in the background, as `agent-board kill` ends it.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::http::Method;
use board_core::pause;
use board_session_host::end::{self, Podman};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::controllable::{self, Refusal};
use crate::ending::{Begun, EndingKey, Outcome};
use crate::error::{Error, chain};
use crate::pipeline::{nothing_at, remote_text};
use crate::routes::Id;
use crate::starting::{self, Standing, StartingSession};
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
    let key = EndingKey::Session(sid.as_str().to_owned());
    let session = match controllable::resolve(&app, &sid).await {
        Ok(session) => session,
        Err(Refusal::Board(error)) => return Err(error),
        Err(refusal) => {
            let pause_ended = end_pause(&app, &sid, IfLive::Leave).await?;
            // The page offers one way to put away what an ended session still shows, so both go.
            let failure = app.resumed_starts().forget_failure(sid.as_str());
            let (outcome, name) = match (pause_ended, failure) {
                (true, _) => ("pause_ended", None),
                (false, Some(failure)) => ("failed_resume_forgotten", failure.name),
                (false, None) => return Err(refuse(&app, &key, remote, refusal.into()).await),
            };
            let mut fields = request_fields(&key, name.as_ref(), remote);
            fields.push(("outcome", outcome.into()));
            record(&app, vec![fields]).await;
            return Ok(json!({"pauseEnded": true}));
        }
    };
    let ending = Ending {
        app: Arc::clone(&app),
        key,
        name: session.name().clone(),
        directory: session.directory().clone(),
    };
    // Begun first, as no pause can be asked for from then on. The ending goes on when the pause
    // cannot be ended, so it is answered all the same.
    let reply = ending.begin(remote);
    if let Err(error) = end_pause(&app, &sid, IfLive::End).await {
        tracing::error!("cannot end the pause of session {sid}:\n{}", chain(&error));
    }
    Ok(reply)
}

/// What becomes of the pause of a session that is live.
#[derive(Clone, Copy, PartialEq, Eq)]
enum IfLive {
    End,
    Leave,
}

/// Ends the pause of the session, and tells whether it did.
async fn end_pause(app: &Arc<AppState>, sid: &Id, if_live: IfLive) -> Result<bool, Error> {
    let sid = sid.clone();
    app.with_lock(move |locked| {
        if if_live == IfLive::Leave && locked.store().is_live(sid.as_str())? {
            return Ok(false);
        }
        let mut board = locked.load(&sid)?;
        let ended = pause::end(&mut board, sid.as_str());
        if ended.changed {
            locked.save(sid.as_str(), &board)?;
            locked.record(ended.events);
        }
        Ok(ended.changed)
    })
    .await
}

/// Ends the starting session `name` as [`end`] ends a session. A name under which a session has
/// registered is refused with its `sid`, and any other name is answered as an unknown path, which
/// is not recorded.
pub(crate) async fn end_starting(
    app: Arc<AppState>,
    name: SessionName,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    match starting::resolve(&app, &name).await? {
        Standing::Starting(StartingSession {
            name, directory, ..
        }) => {
            let ending = Ending {
                app,
                key: EndingKey::Starting(name.clone()),
                name,
                directory,
            };
            Ok(ending.begin(remote))
        }
        Standing::Registered { sid } => {
            let key = EndingKey::Starting(name);
            Err(refuse(&app, &key, remote, Error::Registered { sid }).await)
        }
        Standing::Unknown => Err(nothing_at(
            &Method::POST,
            &format!("/api/start/{name}/ending"),
        )),
    }
}

/// Records the refusal of a request to end what `key` names, and gives it back to be answered.
async fn refuse(
    app: &Arc<AppState>,
    key: &EndingKey,
    remote: Option<IpAddr>,
    refusal: Error,
) -> Error {
    record(app, vec![refused_fields(key, remote, &refusal)]).await;
    refusal
}

/// The ending of one session host, which runs without the board-write lock.
struct Ending {
    app: Arc<AppState>,
    key: EndingKey,
    /// The session host's name.
    name: SessionName,
    /// The control-socket directory the session host listens in.
    directory: SocketDirectory,
}

impl Ending {
    /// Runs the ending in the background, unless one of the same key is under way, which the
    /// request then joins. Returns the reply to the request.
    fn begin(self, remote: Option<IpAddr>) -> Value {
        if self.app.endings().begin(&self.key, remote) == Begun::Started {
            tokio::spawn(self.run());
        }
        json!({"ending": {"state": "ending"}})
    }

    async fn run(self) {
        let search_path = self.app.config.search_path.as_deref();
        // Looked up now rather than at startup, so that a `podman` installed since is found.
        let podman = Podman::find(search_path);
        let result = end::end_session(
            &self.directory,
            &self.name,
            self.app.session_host_timings.ending,
            podman.as_ref(),
        )
        .await;
        let outcome = Outcome::of(result, podman.is_some(), &self.name);
        if let Some(reason) = outcome.reason() {
            self.warn(reason, podman.is_some());
        }
        let requests = self
            .app
            .endings()
            .finish(&self.key, &outcome, Instant::now());
        let events = requests
            .into_iter()
            .enumerate()
            .map(|(index, remote)| {
                let joined = index > 0;
                finished_fields(&self.key, &self.name, remote, joined, &outcome)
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
        let name = &self.name;
        let ended = match &self.key {
            EndingKey::Session(sid) => format!("session {name} ({sid})"),
            EndingKey::Starting(_) => format!("starting session {name}"),
        };
        if podman_found {
            tracing::warn!("cannot end {ended}: {reason}");
        } else {
            let searched = match &self.app.config.search_path {
                Some(path) => format!("PATH {path:?}"),
                None => "no PATH".to_owned(),
            };
            tracing::warn!(
                "cannot end {ended}: {reason} (podman was not found, searched {searched})"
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

fn refused_fields(key: &EndingKey, remote: Option<IpAddr>, refusal: &Error) -> EventFields {
    let name = match key {
        EndingKey::Session(_) => None,
        EndingKey::Starting(name) => Some(name),
    };
    let mut fields = request_fields(key, name, remote);
    fields.push(("outcome", "refused".into()));
    if let Some((status, message)) = refusal.reply() {
        fields.extend([
            ("error", message.into()),
            ("status", status.as_u16().into()),
        ]);
    }
    fields
}

fn finished_fields(
    key: &EndingKey,
    name: &SessionName,
    remote: Option<IpAddr>,
    joined: bool,
    outcome: &Outcome,
) -> EventFields {
    let mut fields = request_fields(key, Some(name), remote);
    fields.push(("outcome", outcome.as_str().into()));
    if let Some(reason) = outcome.reason() {
        fields.push(("error", reason.into()));
    }
    if joined {
        fields.push(("joined", true.into()));
    }
    fields
}

/// The fields that say what a request was for. A starting session has no `sid`, so its events
/// have no `session`.
fn request_fields(
    key: &EndingKey,
    name: Option<&SessionName>,
    remote: Option<IpAddr>,
) -> EventFields {
    let mut fields = Vec::new();
    if let EndingKey::Session(sid) = key {
        fields.push(("session", sid.as_str().into()));
    }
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
    use std::fs;
    use std::net::Ipv6Addr;
    use std::time::Duration;

    use axum::http::StatusCode;

    use super::*;
    use crate::starting_fixture::{Fixture, app_name};

    fn session() -> EndingKey {
        EndingKey::Session("s".to_owned())
    }

    /// The `end_requested` events recorded so far, without their times.
    fn events(fixture: &Fixture) -> Vec<Value> {
        let log = fixture.app.config.state_dir.join("events.jsonl");
        fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                event.as_object_mut().unwrap().remove("at");
                event
            })
            .collect()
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
            object(refused_fields(&session(), remote, &Refusal::Ended.into())),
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
            object(finished_fields(
                &session(),
                &work(),
                remote,
                false,
                &outcome
            )),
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
                &session(),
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

    #[test]
    fn the_events_of_a_starting_session_hold_its_name_and_no_session() {
        let key = EndingKey::Starting(work());
        let refusal = Error::Registered {
            sid: "s".to_owned(),
        };
        assert_eq!(
            object(refused_fields(&key, None, &refusal)),
            json!({
                "keys": ["name", "outcome", "error", "status"],
                "fields": {
                    "name": "work",
                    "outcome": "refused",
                    "error": "this session has registered",
                    "status": 409,
                },
            })
        );
        assert_eq!(
            object(finished_fields(&key, &work(), None, false, &Outcome::Ended)),
            json!({
                "keys": ["name", "outcome"],
                "fields": {"name": "work", "outcome": "ended"},
            })
        );
    }

    #[tokio::test]
    async fn a_starting_session_is_answered_at_once_ended_and_recorded() {
        let fixture = Fixture::new();
        fixture.remember_app();
        let host = fixture.serve_app_once();

        let reply = end_starting(Arc::clone(&fixture.app), app_name(), None)
            .await
            .unwrap();

        assert_eq!(reply, json!({"ending": {"state": "ending"}}));
        tokio::time::timeout(Duration::from_secs(10), async {
            while events(&fixture).is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            events(&fixture),
            [json!({"event": "end_requested", "name": "app", "outcome": "gone"})]
        );
        host.await.unwrap();
    }

    #[tokio::test]
    async fn a_start_that_has_registered_is_refused_with_its_sid() {
        let fixture = Fixture::new();
        fixture.remember_app();
        let host = fixture.serve_app();
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");

        let error = end_starting(Arc::clone(&fixture.app), app_name(), None)
            .await
            .unwrap_err();

        assert_eq!(error.sid(), Some("s"));
        assert_eq!(
            error.reply(),
            Some((
                StatusCode::CONFLICT,
                "this session has registered".to_owned()
            ))
        );
        assert_eq!(events(&fixture).len(), 1);
        host.abort();
    }
}
