//! The route table.
//!
//! The routes are an explicit dispatch on the method and the raw path, not axum's router. That
//! one answers 405 for a known path with another method and decodes the parameters of a path,
//! while the board answers 404 for the first and matches ids undecoded.

use std::fmt;
use std::sync::Arc;

use axum::http::Method;
use serde_json::Value;

use crate::error::Error;
use crate::handlers;
use crate::state::{AppState, Locked};
use board_core::board::Fields;

/// A session or item id: `[A-Za-z0-9_-][A-Za-z0-9_.-]*`. The first character cannot be a dot, so
/// no id is a path of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Id(String);

impl Id {
    fn parse(segment: &str) -> Option<Self> {
        let mut characters = segment.chars();
        let first = characters.next()?;
        let valid = (first.is_ascii_alphanumeric() || matches!(first, '_' | '-'))
            && characters
                .all(|next| next.is_ascii_alphanumeric() || matches!(next, '_' | '-' | '.'));
        valid.then(|| Self(segment.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// The one route that reads nothing the board lock guards.
    Stats,
    /// A watcher's request for its session's input, which takes the board lock for each look at
    /// the board and waits without it.
    ClaimInput(Id),
    Locked(LockedRoute),
}

/// A route that runs under the board-write lock.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LockedRoute {
    Board,
    Session(Id),
    ShowSession(Id),
    PatchSession(Id),
    PatchItem(Id, Id),
    SetUserInput(Id, Id),
    MarkDoneByAgent(Id, Id),
    SetArchived(Id),
    WatcherEnded(Id, Id),
    GetDeployRequest,
    RequestDeploy,
    Shutdown,
}

impl Route {
    /// The route for the method and the raw path, which is matched as it was sent. `None` for a
    /// path that is none of the routes, and for a known one with another method.
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        let segments: Vec<&str> = path.strip_prefix("/api/")?.split('/').collect();
        let locked = match (method.as_str(), segments.as_slice()) {
            ("GET", ["stats"]) => return Some(Self::Stats),
            ("POST", ["sessions", sid, "input"]) => return Some(Self::ClaimInput(Id::parse(sid)?)),
            ("GET", ["board"]) => LockedRoute::Board,
            ("GET", ["sessions", sid]) => LockedRoute::Session(Id::parse(sid)?),
            ("POST", ["sessions", sid, "shown"]) => LockedRoute::ShowSession(Id::parse(sid)?),
            ("PATCH", ["sessions", sid]) => LockedRoute::PatchSession(Id::parse(sid)?),
            ("PATCH", ["sessions", sid, "items", item]) => {
                LockedRoute::PatchItem(Id::parse(sid)?, Id::parse(item)?)
            }
            ("POST", ["sessions", sid, "items", item, "user"]) => {
                LockedRoute::SetUserInput(Id::parse(sid)?, Id::parse(item)?)
            }
            ("POST", ["sessions", sid, "items", item, "done"]) => {
                LockedRoute::MarkDoneByAgent(Id::parse(sid)?, Id::parse(item)?)
            }
            ("POST", ["sessions", sid, "archived"]) => LockedRoute::SetArchived(Id::parse(sid)?),
            ("POST", ["sessions", sid, "watchers", watcher, "ended"]) => {
                LockedRoute::WatcherEnded(Id::parse(sid)?, Id::parse(watcher)?)
            }
            ("GET", ["deploy-requests"]) => LockedRoute::GetDeployRequest,
            ("POST", ["deploy-requests"]) => LockedRoute::RequestDeploy,
            ("POST", ["shutdown"]) => LockedRoute::Shutdown,
            _ => return None,
        };
        Some(Self::Locked(locked))
    }

    /// Serves the request. Its work on files runs on threads meant for blocking, off the async
    /// workers.
    pub async fn serve(self, app: Arc<AppState>, input: Fields) -> Result<Value, Error> {
        match self {
            Self::Stats => {
                tokio::task::spawn_blocking(move || handlers::stats::get(&app, &input)).await?
            }
            Self::ClaimInput(sid) => handlers::watcher::claim_input(app, sid, &input).await,
            Self::Locked(route) => app.with_lock(move |locked| route.run(locked, &input)).await,
        }
    }
}

impl LockedRoute {
    fn run(self, locked: &mut Locked<'_>, input: &Fields) -> Result<Value, Error> {
        match self {
            Self::Board => handlers::board::get(locked),
            Self::Session(sid) => handlers::sessions::get(locked, &sid),
            Self::ShowSession(sid) => handlers::sessions::show(locked, &sid),
            Self::PatchSession(sid) => handlers::sessions::patch(locked, &sid, input),
            Self::SetArchived(sid) => handlers::sessions::set_archived(locked, &sid, input),
            Self::WatcherEnded(sid, watcher) => {
                handlers::watcher::watcher_ended(locked, &sid, &watcher, input)
            }
            Self::PatchItem(sid, item) => handlers::items::patch(locked, &sid, &item, input),
            Self::SetUserInput(sid, item) => {
                handlers::items::set_user_input(locked, &sid, &item, input)
            }
            Self::MarkDoneByAgent(sid, item) => {
                handlers::items::mark_done_by_agent(locked, &sid, &item, input)
            }
            Self::GetDeployRequest => handlers::deploy::get(locked, input),
            Self::RequestDeploy => handlers::deploy::request(locked, input),
            Self::Shutdown => Ok(handlers::shutdown::stop(locked)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(method: &Method, path: &str) -> Option<Route> {
        Route::parse(method, path)
    }

    fn id(text: &str) -> Id {
        Id::parse(text).expect("a valid id")
    }

    #[test]
    fn ids_are_matched_as_the_pattern_says() {
        for valid in ["a", "_", "-a", "a.b", "A-1_z.9", "a..b"] {
            assert!(Id::parse(valid).is_some(), "{valid}");
        }
        for invalid in ["", ".", "..", ".a", "a/b", "a%2Fb", "a b", "é", "a\n"] {
            assert!(Id::parse(invalid).is_none(), "{invalid:?}");
        }
    }

    #[test]
    fn a_route_is_the_method_with_the_path() {
        assert_eq!(
            parse(&Method::PATCH, "/api/sessions/s/items/i"),
            Some(Route::Locked(LockedRoute::PatchItem(id("s"), id("i"))))
        );
        assert_eq!(parse(&Method::GET, "/api/stats"), Some(Route::Stats));
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s/input"),
            Some(Route::ClaimInput(id("s")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s/watchers/w.1/ended"),
            Some(Route::Locked(LockedRoute::WatcherEnded(id("s"), id("w.1"))))
        );
    }

    #[test]
    fn a_known_path_with_another_method_is_no_route() {
        assert_eq!(parse(&Method::POST, "/api/board"), None);
        assert_eq!(parse(&Method::GET, "/api/shutdown"), None);
        assert_eq!(parse(&Method::GET, "/api/sessions/s/shown"), None);
        assert_eq!(parse(&Method::GET, "/api/sessions/s/input"), None);
    }

    #[test]
    fn paths_are_not_normalised() {
        for path in [
            "/api/board/",
            "/api//board",
            "/api/sessions/s%20x",
            "/api/sessions/",
            "/api/sessions/s/items/i/",
            "/API/board",
        ] {
            assert_eq!(parse(&Method::GET, path), None, "{path}");
            assert_eq!(parse(&Method::POST, path), None, "{path}");
        }
    }
}
