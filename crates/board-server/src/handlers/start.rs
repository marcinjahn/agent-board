//! Starting a session from the page, one start at a time and without the board-write lock.

use std::net::IpAddr;
use std::sync::Arc;

use board_core::board::Fields;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::error::Error;
use crate::pipeline::remote_text;
use crate::start::command::StartLocation;
use crate::start::{self, StartRequest, Started};
use crate::state::AppState;

const EVENT: &str = "session_started";

/// Starts the session the request asks for and answers with its name, once its window is open
/// and it is up. The session's link to a board is not waited for.
pub(crate) async fn start(
    app: Arc<AppState>,
    body: Fields,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    let home = app.config.start.home.clone();
    let request =
        tokio::task::spawn_blocking(move || StartRequest::from_request(&body, home.as_deref()))
            .await??;
    let started = {
        let _start = app.starts.lock().await;
        let (app, starting) = (Arc::clone(&app), request.clone());
        tokio::task::spawn_blocking(move || {
            let prepared = start::prepare(&app)?;
            start::run(&app, &prepared, &starting)
        })
        .await?
        .inspect_err(|failure| {
            tracing::warn!("cannot start a session in {}: {failure}", request.directory);
        })?
    };
    record(&app, event_fields(&started, &request, remote)).await;
    let mut reply = json!({"name": started.name.as_str()});
    if let Some(warning) = started.warning() {
        reply["warning"] = warning.into();
    }
    Ok(reply)
}

/// Writes the event off the async workers.
async fn record(app: &Arc<AppState>, fields: Vec<(&'static str, Value)>) {
    let app = Arc::clone(app);
    let written = tokio::task::spawn_blocking(move || {
        app.events().record(Timestamp::now(), EVENT, fields);
    })
    .await;
    if let Err(error) = written {
        tracing::warn!("cannot record a started session: {error}");
    }
}

fn event_fields(
    started: &Started,
    request: &StartRequest,
    remote: Option<IpAddr>,
) -> Vec<(&'static str, Value)> {
    let location = match request.location {
        StartLocation::Host => "host",
        StartLocation::Cage(_) => "cage",
    };
    let mut fields = vec![
        ("name", started.name.as_str().into()),
        ("location", location.into()),
        ("directory", request.directory.as_str().into()),
    ];
    if let StartLocation::Cage(mode) = request.location {
        fields.push(("mode", mode.as_str().into()));
    }
    if let Some(prompt) = &request.prompt {
        fields.push(("prompt", prompt.as_str().into()));
    }
    if let Some(remote) = remote {
        fields.push(("remote", remote_text(remote).into()));
    }
    fields
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use board_desktop::placement::Placed;

    use super::*;
    use crate::start::command::CageMode;

    fn started() -> Started {
        Started {
            name: "app".parse().unwrap(),
            placed: Placed::Unplaced,
        }
    }

    fn keys(fields: &[(&'static str, Value)]) -> Vec<&'static str> {
        fields.iter().map(|(key, _)| *key).collect()
    }

    #[test]
    fn a_host_start_records_no_mode_and_leaves_out_what_is_unknown() {
        let request = StartRequest {
            directory: "/work/app".to_owned(),
            location: StartLocation::Host,
            prompt: None,
        };

        let fields = event_fields(&started(), &request, None);

        assert_eq!(keys(&fields), ["name", "location", "directory"]);
        assert_eq!(fields[1].1, "host");
    }

    #[test]
    fn a_cage_start_records_its_mode_prompt_and_caller() {
        let request = StartRequest {
            directory: "/work/app".to_owned(),
            location: StartLocation::Cage(CageMode::DontAsk),
            prompt: Some("go".to_owned()),
        };
        let remote = Some(IpAddr::V6(Ipv6Addr::LOCALHOST));

        let fields = event_fields(&started(), &request, remote);

        assert_eq!(
            fields,
            [
                ("name", json!("app")),
                ("location", json!("cage")),
                ("directory", json!("/work/app")),
                ("mode", json!("dont-ask")),
                ("prompt", json!("go")),
                ("remote", json!("::1")),
            ]
        );
    }
}
