//! The images the board takes for a session: what counts as an image, the images directory that
//! holds them, and which sessions can read it.

use std::io;
use std::path::Component;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use board_core::config::Config;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SocketDirectory;
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::error::{Error, chain};
use crate::images::image::{ImageType, MAX_IMAGE_BYTES};
use crate::session_hosts;
use crate::state::AppState;

pub(crate) mod directory;
pub(crate) mod image;

/// How often the images directory is swept.
const SWEEP_INTERVAL: Duration = Duration::from_hours(1);

/// Why an image is not taken.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ImageError {
    #[error("the image is not valid base64")]
    NotBase64,
    #[error("only PNG, JPEG, GIF and WebP images are taken")]
    UnknownType,
    #[error("the image is larger than 5 MiB")]
    TooLarge,
    /// The images directory, or the session host's directory in it, is a symbolic link or no
    /// directory.
    #[error("the board's images directory is not a directory of its own")]
    NotOwnDirectory,
    /// The path of the state directory holds what cannot be pasted into a session as a path.
    #[error("the board's images directory has a character in its path that a session cannot take")]
    PathCharacter,
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<ImageError> for Error {
    fn from(error: ImageError) -> Self {
        let status = match error {
            ImageError::NotBase64 | ImageError::UnknownType => StatusCode::BAD_REQUEST,
            ImageError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ImageError::NotOwnDirectory | ImageError::PathCharacter => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
            ImageError::Io(source) => return Self::ImagesDirectory(source),
        };
        Self::rejected(status, error.to_string())
    }
}

/// The images the board takes, as the page is told.
pub(crate) fn accepted() -> Value {
    json!({
        "maxBytes": MAX_IMAGE_BYTES,
        "types": ImageType::ALL.map(ImageType::media_type),
    })
}

/// Whether a session running in `location` can read the images directory. A cage reaches only
/// `~/.claude` and its work roots, at the paths they have on the host.
pub(crate) fn readable_from(config: &Config, location: SessionLocation) -> bool {
    match location {
        SessionLocation::Host => true,
        SessionLocation::Cage => {
            let state_dir = &config.state_dir;
            let leads_up = state_dir
                .components()
                .any(|component| component == Component::ParentDir);
            let claude = config.start.home.as_ref().map(|home| home.join(".claude"));
            !leads_up
                && claude
                    .iter()
                    .chain(&config.start.cage_work_roots)
                    .any(|root| state_dir.starts_with(root))
        }
    }
}

/// Sweeps the images directory at once and then every so often, until the server stops.
pub(crate) async fn keep_bounded(state: Arc<AppState>, shutdown: CancellationToken) {
    loop {
        if let Err(error) = sweep(&state).await {
            tracing::error!("sweeping the images directory failed:\n{}", chain(&error));
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(SWEEP_INTERVAL) => {}
        }
    }
}

async fn sweep(state: &AppState) -> Result<(), Error> {
    let images = Arc::clone(&state.images);
    let sockets = state
        .config
        .control_sockets
        .clone()
        .map(SocketDirectory::new);
    tokio::task::spawn_blocking(move || {
        let live = sockets.as_ref().and_then(session_hosts::with_socket);
        images.sweep(live.as_deref(), Timestamp::now())
    })
    .await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(error: ImageError) -> Option<(u16, String)> {
        Error::from(error)
            .reply()
            .map(|(status, message)| (status.as_u16(), message))
    }

    #[test]
    fn each_refusal_has_its_status_and_sentence() {
        let cases = [
            (ImageError::NotBase64, 400, "the image is not valid base64"),
            (
                ImageError::UnknownType,
                400,
                "only PNG, JPEG, GIF and WebP images are taken",
            ),
            (ImageError::TooLarge, 413, "the image is larger than 5 MiB"),
            (
                ImageError::NotOwnDirectory,
                500,
                "the board's images directory is not a directory of its own",
            ),
            (
                ImageError::PathCharacter,
                500,
                "the board's images directory has a character in its path that a session cannot take",
            ),
        ];
        for (error, status, sentence) in cases {
            assert_eq!(reply(error), Some((status, sentence.to_owned())));
        }
    }

    #[test]
    fn any_other_failure_is_the_servers_own() {
        assert_eq!(reply(io::Error::other("disk on fire").into()), None);
    }

    fn config(state_dir: &str, home: Option<&str>) -> Config {
        Config::from_lookup(
            |name| match name {
                "SESSION_BOARD_STATE" => Some(state_dir.to_owned()),
                "SESSION_BOARD_PROJECTS_DIR" => Some("/srv/projects".to_owned()),
                "SESSION_BOARD_CAGE_WORK_ROOTS" => Some("/work,/srv/code".to_owned()),
                _ => None,
            },
            home.map(std::path::Path::new),
        )
        .unwrap()
    }

    #[test]
    fn a_session_on_the_host_reads_every_images_directory() {
        for state_dir in [
            "/home/tester/.claude/session-board",
            "/var/board",
            "/a/../b",
        ] {
            let config = config(state_dir, Some("/home/tester"));
            assert!(readable_from(&config, SessionLocation::Host), "{state_dir}");
        }
    }

    #[test]
    fn a_cage_reads_the_images_directory_under_the_claude_directory_and_the_work_roots() {
        let cases = [
            ("/home/tester/.claude/session-board", true),
            ("/home/tester/.claude", true),
            ("/work/board", true),
            ("/srv/code/a/b", true),
            ("/home/tester/.claude-other/session-board", false),
            ("/home/tester/board", false),
            ("/workshop/board", false),
            ("/srv/board", false),
            ("/work/../var/board", false),
            ("/var/../work/board", false),
            ("work/board", false),
        ];
        for (state_dir, readable) in cases {
            let config = config(state_dir, Some("/home/tester"));
            assert_eq!(
                readable_from(&config, SessionLocation::Cage),
                readable,
                "{state_dir}"
            );
        }
    }

    #[test]
    fn without_a_home_directory_a_cage_reads_only_the_work_roots() {
        let claude = config("/home/tester/.claude/session-board", None);
        let work_root = config("/work/board", None);

        assert!(!readable_from(&claude, SessionLocation::Cage));
        assert!(readable_from(&work_root, SessionLocation::Cage));
    }
}
