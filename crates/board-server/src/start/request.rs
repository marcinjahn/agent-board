//! The request to start a session, as the page sends it, checked before anything is started.

use std::fs;
use std::path::{Path, PathBuf};

use board_core::board::Fields;
use board_core::config::{DeployHubSettings, expand_home};
use board_core::start_location::{CageMode, StartLocation, UnknownCageMode};
use board_session_host::protocol::SessionLocation;
use serde_json::Value;

use super::command::Given;
use super::id::StartId;
use crate::error::Error;

/// A valid request to start a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartRequest {
    /// The absolute path of the directory the session starts in: the canonical one of a directory
    /// the user chose, or the one on record for a conversation to resume.
    pub directory: String,
    pub location: StartLocation,
    pub given: Given,
    /// Whether the session opens in a window, `None` to leave it to the setting.
    pub window: Option<bool>,
}

impl StartRequest {
    /// Reads `{directory, location, mode, prompt, window}`. A directory may start with `~`, which stands
    /// for `home`. It reads the file system to find the directory.
    pub fn from_request(body: &Fields, home: Option<&Path>) -> Result<Self, Error> {
        let directory = directory(body, home)?;
        let location = start_location(body, asked_location(body)?.ok_or_else(bad_location)?)?;
        let given = match body.get("prompt") {
            None | Some(Value::Null) => Given::Nothing,
            Some(Value::String(prompt)) if prompt.trim().is_empty() => Given::Nothing,
            Some(Value::String(prompt)) => Given::Prompt(prompt.clone()),
            Some(_) => return Err(Error::bad_request("prompt must be a string")),
        };
        Ok(Self {
            directory,
            location,
            given,
            window: window(body)?,
        })
    }

    /// The start `start` of a deploy hub in `directory`, the canonical one of the settings.
    pub fn of_deploy_hub(directory: String, settings: &DeployHubSettings, start: StartId) -> Self {
        Self {
            directory,
            location: settings.location,
            given: Given::Hub {
                prompt: settings.prompt.clone(),
                model: settings.model.clone(),
                start,
            },
            window: Some(settings.open_window),
        }
    }
}

/// A valid request to start an ended session again: where and whether in a window, and nothing
/// else, as all the rest comes from the board's record of the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResumedStartRequest {
    body: Fields,
    asked: Option<SessionLocation>,
    /// Whether the session opens in a window, `None` to leave it to the setting.
    pub window: Option<bool>,
}

impl ResumedStartRequest {
    /// Reads `{location, mode, window}`, all optional. A body with anything else is refused.
    pub fn from_request(body: Fields) -> Result<Self, Error> {
        if let Some(other) = body
            .keys()
            .find(|member| !matches!(member.as_str(), "location" | "mode" | "window"))
        {
            return Err(Error::bad_request(format!(
                "a resumed start takes a location, a mode and a window, not {other}"
            )));
        }
        let window = window(&body)?;
        // Read for either location, so that a body that is wrong whatever the session's own
        // location is refused before the session is looked at.
        let asked = asked_location(&body)?;
        cage_mode(&body)?;
        if let Some(asked) = asked {
            start_location(&body, asked)?;
        }
        Ok(Self {
            body,
            asked,
            window,
        })
    }

    /// Where to start a session that ran in `ran_in`: there, unless the request names a location.
    pub fn location(&self, ran_in: SessionLocation) -> Result<StartLocation, Error> {
        start_location(&self.body, self.asked.unwrap_or(ran_in))
    }
}

fn bad_location() -> Error {
    Error::bad_request("location must be cage or host")
}

/// The location the body names, `None` when it names none.
fn asked_location(body: &Fields) -> Result<Option<SessionLocation>, Error> {
    match body.get("location") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(location)) => location.parse().map(Some).map_err(|_| bad_location()),
        Some(_) => Err(bad_location()),
    }
}

/// `location` with the mode of the body, which only a cage takes.
fn start_location(body: &Fields, location: SessionLocation) -> Result<StartLocation, Error> {
    match location {
        SessionLocation::Cage => Ok(StartLocation::Cage(cage_mode(body)?)),
        SessionLocation::Host if is_given(body, "mode") => {
            Err(Error::bad_request("mode is only for a cage"))
        }
        SessionLocation::Host => Ok(StartLocation::Host),
    }
}

/// Whether the body asks for a window, `None` when it does not say.
fn window(body: &Fields) -> Result<Option<bool>, Error> {
    match body.get("window") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(window)) => Ok(Some(*window)),
        Some(_) => Err(Error::bad_request("window must be true or false")),
    }
}

fn is_given(body: &Fields, field: &str) -> bool {
    body.get(field).is_some_and(|value| !value.is_null())
}

fn cage_mode(body: &Fields) -> Result<CageMode, Error> {
    let mode = match body.get("mode") {
        None | Some(Value::Null) => Ok(CageMode::default()),
        Some(Value::String(mode)) => mode.parse(),
        Some(_) => Err(UnknownCageMode),
    };
    mode.map_err(|error| Error::bad_request(error.to_string()))
}

/// The directory of the request, made canonical.
fn directory(body: &Fields, home: Option<&Path>) -> Result<String, Error> {
    let given = body
        .get("directory")
        .and_then(Value::as_str)
        .and_then(|text| expand_home(text, home))
        .filter(|path| path.is_absolute())
        .ok_or_else(|| Error::bad_request("give the directory as an absolute path"))?;
    canonical_directory(&given).map_err(|error| Error::bad_request(error.to_string()))
}

/// Why no session can start in a directory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum UnusableDirectory {
    #[error("there is no directory at {}", .0.display())]
    Missing(PathBuf),
    #[error("the directory {} has a path that is not valid UTF-8", .0.display())]
    NotUtf8(PathBuf),
}

/// The canonical path of the directory `given`, which is absolute.
pub(crate) fn canonical_directory(given: &Path) -> Result<String, UnusableDirectory> {
    let canonical = fs::canonicalize(given)
        .ok()
        .filter(|canonical| canonical.is_dir())
        .ok_or_else(|| UnusableDirectory::Missing(given.to_owned()))?;
    canonical
        .into_os_string()
        .into_string()
        .map_err(|_| UnusableDirectory::NotUtf8(given.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use serde_json::json;

    use super::*;

    fn fields(value: Value) -> Fields {
        match value {
            Value::Object(fields) => fields,
            _ => unreachable!("the test gives an object"),
        }
    }

    fn message(result: Result<StartRequest, Error>) -> String {
        let error = result.unwrap_err();
        let (status, message) = error.reply().unwrap();
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST, "{message}");
        message
    }

    fn canonical(path: &Path) -> String {
        fs::canonicalize(path)
            .unwrap()
            .into_os_string()
            .into_string()
            .unwrap()
    }

    #[test]
    fn a_cage_defaults_to_the_auto_mode_and_no_prompt() {
        let directory = tempfile::tempdir().unwrap();
        let body = fields(json!({"directory": directory.path(), "location": "cage"}));

        let request = StartRequest::from_request(&body, None).unwrap();

        assert_eq!(
            request,
            StartRequest {
                directory: canonical(directory.path()),
                location: StartLocation::Cage(CageMode::Auto),
                given: Given::Nothing,
                window: None,
            }
        );
    }

    #[test]
    fn a_request_may_say_whether_the_session_opens_in_a_window() {
        let directory = tempfile::tempdir().unwrap();
        for (given, window) in [
            (json!(true), Some(true)),
            (json!(false), Some(false)),
            (Value::Null, None),
        ] {
            let start = fields(json!({
                "directory": directory.path(), "location": "host", "window": given,
            }));
            let resumed = fields(json!({"window": given}));

            assert_eq!(
                StartRequest::from_request(&start, None).unwrap().window,
                window
            );
            assert_eq!(
                ResumedStartRequest::from_request(resumed).unwrap().window,
                window
            );
        }
        for given in [json!("false"), json!(0), json!([])] {
            let body = fields(json!({
                "directory": directory.path(), "location": "host", "window": given,
            }));

            assert_eq!(
                message(StartRequest::from_request(&body, None)),
                "window must be true or false",
                "{given}"
            );
        }
    }

    #[test]
    fn a_cage_takes_its_mode_and_a_host_takes_none() {
        let directory = tempfile::tempdir().unwrap();
        let cage = fields(json!({
            "directory": directory.path(), "location": "cage", "mode": "plan", "prompt": "-go",
        }));
        let host = fields(json!({"directory": directory.path(), "location": "host", "mode": null}));

        let cage = StartRequest::from_request(&cage, None).unwrap();
        let host = StartRequest::from_request(&host, None).unwrap();

        assert_eq!(cage.location, StartLocation::Cage(CageMode::Plan));
        assert_eq!(cage.given, Given::Prompt("-go".to_owned()));
        assert_eq!(host.location, StartLocation::Host);
    }

    #[test]
    fn a_blank_prompt_counts_as_none() {
        let directory = tempfile::tempdir().unwrap();
        for prompt in [json!(""), json!(" \n\t"), Value::Null] {
            let body = fields(json!({
                "directory": directory.path(), "location": "host", "prompt": prompt,
            }));

            assert_eq!(
                StartRequest::from_request(&body, None).unwrap().given,
                Given::Nothing
            );
        }
    }

    #[test]
    fn a_tilde_stands_for_the_home_directory() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("code")).unwrap();
        for (given, expected) in [
            ("~", home.path().to_owned()),
            ("~/code", home.path().join("code")),
        ] {
            let body = fields(json!({"directory": given, "location": "host"}));

            let request = StartRequest::from_request(&body, Some(home.path())).unwrap();

            assert_eq!(request.directory, canonical(&expected), "{given}");
        }
    }

    #[test]
    fn the_directory_is_made_canonical() {
        let scratch = tempfile::tempdir().unwrap();
        let real = scratch.path().join("real");
        fs::create_dir(&real).unwrap();
        symlink(&real, scratch.path().join("link")).unwrap();
        let given = format!("{}/link/../link/.", scratch.path().display());
        let body = fields(json!({"directory": given, "location": "host"}));

        let request = StartRequest::from_request(&body, None).unwrap();

        assert_eq!(request.directory, canonical(&real));
    }

    #[test]
    fn a_directory_that_is_not_absolute_is_refused() {
        for directory in [
            json!("code/app"),
            json!("~/code"),
            json!("~other/code"),
            json!(""),
            json!(7),
            Value::Null,
        ] {
            let body = fields(json!({"directory": directory, "location": "host"}));

            assert_eq!(
                message(StartRequest::from_request(&body, None)),
                "give the directory as an absolute path",
                "{directory}"
            );
        }
        let body = fields(json!({"location": "host"}));
        assert_eq!(
            message(StartRequest::from_request(&body, None)),
            "give the directory as an absolute path"
        );
    }

    #[test]
    fn a_missing_directory_or_a_file_is_no_directory() {
        let scratch = tempfile::tempdir().unwrap();
        let file = scratch.path().join("file");
        fs::write(&file, "").unwrap();
        for path in [scratch.path().join("missing"), file] {
            let body = fields(json!({"directory": path, "location": "host"}));

            assert_eq!(
                message(StartRequest::from_request(&body, None)),
                format!("there is no directory at {}", path.display())
            );
        }
    }

    #[test]
    fn the_location_is_cage_or_host() {
        let directory = tempfile::tempdir().unwrap();
        for location in [json!("Cage"), json!(""), json!(1), Value::Null] {
            let body = fields(json!({"directory": directory.path(), "location": location}));

            assert_eq!(
                message(StartRequest::from_request(&body, None)),
                "location must be cage or host",
                "{location}"
            );
        }
        let body = fields(json!({"directory": directory.path()}));
        assert_eq!(
            message(StartRequest::from_request(&body, None)),
            "location must be cage or host"
        );
    }

    #[test]
    fn an_unknown_mode_names_the_modes() {
        let directory = tempfile::tempdir().unwrap();
        for mode in [json!("yolo"), json!(""), json!(3)] {
            let body = fields(json!({
                "directory": directory.path(), "location": "cage", "mode": mode,
            }));

            assert_eq!(
                message(StartRequest::from_request(&body, None)),
                "mode must be one of auto, default, accept-edits, plan, dont-ask, bypass",
                "{mode}"
            );
        }
    }

    #[test]
    fn a_mode_is_only_for_a_cage() {
        let directory = tempfile::tempdir().unwrap();
        let body = fields(json!({
            "directory": directory.path(), "location": "host", "mode": "auto",
        }));

        assert_eq!(
            message(StartRequest::from_request(&body, None)),
            "mode is only for a cage"
        );
    }

    #[test]
    fn a_prompt_must_be_text() {
        let directory = tempfile::tempdir().unwrap();
        let body = fields(json!({
            "directory": directory.path(), "location": "host", "prompt": ["go"],
        }));

        assert_eq!(
            message(StartRequest::from_request(&body, None)),
            "prompt must be a string"
        );
    }
}
