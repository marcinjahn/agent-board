//! The watcher's requests: its long poll for the session's input, and the report of its end.

use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use board_core::board::Fields;
use board_core::delivery::{self, Report, WatcherEnd};
use board_core::json::is_truthy;
use board_core::time::epoch_seconds;
use serde_json::{Number, Value, json};
use tokio::sync::futures::OwnedNotified;

use crate::error::Error;
use crate::routes::Id;
use crate::state::{AppState, Locked};

/// The longest a request is held open waiting for input, in seconds.
const MAX_WAIT_SECONDS: u8 = 30;

/// A watcher's request for its session's input: `{watcher, start?, pid?, wait?}`.
struct Claim {
    watcher: String,
    /// Set on a watcher's first request, which makes it the session's watcher.
    starts: bool,
    pid: Option<Value>,
    /// How long the request may be held for input, as granted.
    wait: Option<Number>,
}

impl Claim {
    fn from_request(body: &Fields) -> Result<Self, Error> {
        let watcher = match body.get("watcher") {
            Some(Value::String(watcher)) if !watcher.is_empty() => watcher.clone(),
            _ => return Err(Error::bad_request("name the watcher in `watcher`")),
        };
        Ok(Self {
            watcher,
            starts: body.get("start").is_some_and(is_truthy),
            pid: body.get("pid").cloned(),
            wait: body.get("wait").and_then(granted_wait),
        })
    }

    fn wait(&self) -> Duration {
        self.wait
            .as_ref()
            .and_then(Number::as_f64)
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
            .unwrap_or_default()
    }
}

/// The wait a request asked for, which must be a positive number, capped at
/// [`MAX_WAIT_SECONDS`]. A wait under the cap keeps the integer or float type it was sent with.
fn granted_wait(asked: &Value) -> Option<Number> {
    let Value::Number(asked) = asked else {
        return None;
    };
    let seconds = asked.as_f64()?;
    if seconds <= 0.0 {
        None
    } else if seconds > f64::from(MAX_WAIT_SECONDS) {
        Some(MAX_WAIT_SECONDS.into())
    } else {
        Some(asked.clone())
    }
}

/// What one look at the board decided.
enum Pass {
    Answer(Report),
    /// Nothing to report yet: wait until `written` fires on a write to the session's board, or
    /// until `until`, whichever comes first, then look again.
    Hold {
        written: Pin<Box<OwnedNotified>>,
        until: Instant,
    },
}

/// What the user handed back or requested and the session has not confirmed yet.
///
/// A watcher names itself in `watcher` and says `start` in its first request, which makes it the
/// session's watcher and supersedes any older one. With `wait`, a request that has nothing to
/// report is held open until there is something, the board is written, a redelivery falls due or
/// the wait is over, without holding the board lock meanwhile.
pub(crate) async fn claim_input(
    app: Arc<AppState>,
    sid: Id,
    body: &Fields,
) -> Result<Value, Error> {
    let claim = Arc::new(Claim::from_request(body)?);
    let deadline = Instant::now() + claim.wait();
    let mut starting = claim.starts;
    let mut report = loop {
        let pass = {
            let (claim, sid) = (Arc::clone(&claim), sid.clone());
            app.with_lock(move |locked| look(locked, &sid, &claim, starting, deadline))
                .await?
        };
        starting = false;
        match pass {
            Pass::Answer(report) => break report,
            Pass::Hold { written, until } => {
                let holding = app.listeners().hold(sid.as_str(), &claim.watcher);
                tokio::select! {
                    () = written => {}
                    () = tokio::time::sleep_until(until.into()) => {}
                }
                holding.release();
            }
        }
    };
    report.wait.clone_from(&claim.wait);
    Ok(serde_json::to_value(report)?)
}

/// Looks at the session's board for the watcher: takes the session over on its start, and
/// reports what is due to it, or says how long to wait for more.
fn look(
    locked: &mut Locked<'_>,
    sid: &Id,
    claim: &Claim,
    starting: bool,
    deadline: Instant,
) -> Result<Pass, Error> {
    let watcher = claim.watcher.as_str();
    if starting {
        locked.record(delivery::watcher_started(sid.as_str(), watcher, claim.pid.as_ref()).into());
    }
    let mut board = locked.load(sid)?;
    if starting && delivery::take_over(&mut board, watcher) {
        locked.save(sid.as_str(), &board)?;
    }
    if delivery::is_superseded(&board, watcher) {
        return Ok(Pass::Answer(Report::superseded()));
    }

    let listeners = locked.app().listeners();
    listeners.hear(sid.as_str(), watcher);
    let now = epoch_seconds(locked.at());
    let redeliver_after = locked.app().config.redeliver_after;
    let reported = delivery::report(&mut board, sid.as_str(), watcher, now, redeliver_after)?;
    if reported.changed {
        locked.save(sid.as_str(), &board)?;
    }
    locked.record(reported.events);
    let report = reported.value;
    if report.has_input() || report.watching == 0 || Instant::now() >= deadline {
        return Ok(Pass::Answer(report));
    }

    let until = delivery::next_redelivery(&board, redeliver_after)?.map_or(deadline, |due| {
        let due_in = Duration::try_from_secs_f64(due - now).unwrap_or_default();
        deadline.min(Instant::now() + due_in)
    });
    // Registered while the board lock is still held: a write that comes after this look and
    // before the wait begins wakes the wait all the same.
    let mut written = Box::pin(listeners.changed(sid.as_str()).notified_owned());
    written.as_mut().enable();
    Ok(Pass::Hold { written, until })
}

/// Records that a watcher ended, `{reason, detail?}`, and settles the deliveries it was last
/// given. A session whose board is missing or cannot be read has its watcher's end recorded all
/// the same.
pub(crate) fn watcher_ended(
    locked: &mut Locked<'_>,
    sid: &Id,
    watcher: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let end = WatcherEnd::from_request(body.get("reason"), body.get("detail"))?;
    locked
        .app()
        .listeners()
        .end(sid.as_str(), watcher.as_str(), end.reason.as_str());
    let mut board = locked.load(sid).ok();
    let ended = delivery::watcher_ended(board.as_mut(), sid.as_str(), watcher.as_str(), &end);
    if let Some(board) = board.as_ref().filter(|_| ended.changed) {
        locked.save(sid.as_str(), board)?;
    }
    locked.record(ended.events);
    Ok(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn granted(asked: &Value) -> Option<Value> {
        granted_wait(asked).map(Value::Number)
    }

    #[test]
    fn a_wait_must_be_a_positive_number_and_is_capped() {
        assert_eq!(granted(&json!(5)), Some(json!(5)));
        assert_eq!(granted(&json!(0.5)), Some(json!(0.5)));
        assert_eq!(granted(&json!(30.0)), Some(json!(30.0)));
        assert_eq!(granted(&json!(45.5)), Some(json!(30)));
        assert_eq!(granted(&json!(1e30)), Some(json!(30)));
        for refused in [
            json!(0),
            json!(-1),
            json!(0.0),
            json!(true),
            json!("5"),
            json!(null),
        ] {
            assert_eq!(granted(&refused), None, "{refused}");
        }
    }
}
