//! Taking an image for a controllable session.

use std::net::IpAddr;
use std::sync::Arc;

use axum::http::StatusCode;
use board_core::board::Fields;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::controllable;
use crate::error::Error;
use crate::images::image::Image;
use crate::images::{ImageError, readable_from};
use crate::pipeline::remote_text;
use crate::routes::Id;
use crate::session_hosts;
use crate::state::AppState;

const EVENT: &str = "image_taken";

/// Stores the image in the field `data` where the session can read it, and answers its path.
pub(crate) async fn take(
    app: Arc<AppState>,
    sid: Id,
    input: Fields,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    let session = controllable::resolve(&app, &sid).await?;
    let image = tokio::task::spawn_blocking(move || {
        let data = input.get("data").and_then(Value::as_str);
        Image::from_base64(data.ok_or(ImageError::NotBase64)?)
    })
    .await??;
    let info = session.info().await?;
    if !readable_from(&app.config, info.location) {
        return Err(Error::rejected(
            StatusCode::CONFLICT,
            "this cage cannot read the board's images directory",
        ));
    }
    // One piece of work, so that an image that was stored is recorded even when the client is gone
    // by then.
    tokio::task::spawn_blocking(move || {
        let live = session_hosts::with_socket(session.directory());
        let now = Timestamp::now();
        let path = app
            .images
            .take(session.name(), &image, live.as_deref(), now)?;
        let file = path.file_name().and_then(|name| name.to_str());
        let media_type = image.image_type().media_type();
        let bytes = image.data().len();

        let mut fields = vec![
            ("session", session.sid().as_str().into()),
            ("name", session.name().as_str().into()),
            ("file", file.into()),
            ("type", media_type.into()),
            ("bytes", bytes.into()),
        ];
        if let Some(remote) = remote {
            fields.push(("remote", remote_text(remote).into()));
        }
        app.events().record(now, EVENT, fields);

        Ok(json!({
            "path": path.to_str().ok_or(ImageError::PathCharacter)?,
            "type": media_type,
            "bytes": bytes,
        }))
    })
    .await?
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use board_session_host::protocol::SessionLocation;

    use super::*;
    use crate::starting_fixture::{Fixture, answer_listing};

    #[tokio::test]
    async fn an_image_is_taken_while_another_request_holds_the_board_lock() {
        let fixture = Fixture::new();
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");
        let listener = fixture.listen_as_app();
        let input = Fields::from_iter([("data".to_owned(), "iVBORw0KGgo=".into())]);
        let taking = tokio::spawn(take(
            Arc::clone(&fixture.app),
            Id::parse("s").unwrap(),
            input,
            None,
        ));

        // The session host is asked only once the board has been read.
        let (stream, _) = listener.accept().await.unwrap();
        let (locked, is_locked) = tokio::sync::oneshot::channel();
        let (release, released) = mpsc::channel::<()>();
        let app = Arc::clone(&fixture.app);
        let holder = tokio::task::spawn_blocking(move || {
            let _held = app.lock();
            locked.send(()).unwrap();
            let _ = released.recv();
        });
        is_locked.await.unwrap();
        answer_listing(stream, SessionLocation::Host).await;
        let taken = tokio::time::timeout(Duration::from_secs(10), taking).await;
        drop(release);
        holder.await.unwrap();

        let reply = taken.unwrap().unwrap().unwrap();
        assert_eq!(reply["type"], "image/png");
        assert_eq!(reply["bytes"], 8);
    }
}
