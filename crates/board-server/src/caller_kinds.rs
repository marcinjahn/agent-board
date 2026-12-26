//! The table of the kinds of caller: which of them each thing the board serves is for.
//!
//! The table says more than is enforced. A row is enforced only if it has a sentence that refuses
//! the others; every other row states whom the thing is for, and is served to anyone who can reach
//! the board.

use crate::caller::Caller;
use crate::error::Error;
use crate::routes::{LockedRoute, PushRoute, Route};

/// A kind of caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallerKind {
    /// A Claude Code session, by its session key.
    Session,
    /// A device with the page, by its device token.
    Device,
    /// Whoever is on the owner's channel. A session on the host has the user's id as well, so it
    /// can be one too.
    Owner,
}

impl CallerKind {
    /// Whether `caller` shows itself as this kind. Neither keys nor tokens are looked at here, as
    /// no enforced row is for a session or a device.
    const fn is_shown_by(self, caller: &Caller) -> bool {
        match self {
            Self::Owner => caller.is_on_owners_channel(),
            Self::Session | Self::Device => false,
        }
    }
}

/// The kinds a thing is for, and how a caller can show its kind there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    /// For anyone who can reach the board.
    Open,
    /// The request can carry a header.
    Header(&'static [CallerKind]),
    /// A browser opens it without a header of the page's choosing, so a terminal ticket in the
    /// address stands for the caller.
    Ticket(&'static [CallerKind]),
    /// The page shows it as an image, so the request can carry no header.
    NoHeader(&'static [CallerKind]),
}

/// What the table says of one thing the board serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Row {
    access: Access,
    /// The answer to a caller of another kind, for a row that is enforced.
    refusal: Option<&'static str>,
}

impl Row {
    const OPEN: Self = Self::stated(Access::Open);
    const SESSION: Self = Self::stated(Access::Header(&[CallerKind::Session]));
    const DEVICE: Self = Self::stated(Access::Header(&[CallerKind::Device]));
    const SESSION_OR_DEVICE: Self =
        Self::stated(Access::Header(&[CallerKind::Session, CallerKind::Device]));
    const OWNER: Self = Self::stated(Access::Header(&[CallerKind::Owner]));
    const DEVICE_OR_OWNER: Self =
        Self::stated(Access::Header(&[CallerKind::Device, CallerKind::Owner]));

    const fn stated(access: Access) -> Self {
        Self {
            access,
            refusal: None,
        }
    }

    const fn enforced(self, refusal: &'static str) -> Self {
        Self {
            access: self.access,
            refusal: Some(refusal),
        }
    }

    /// Lets `caller` through, unless the row is enforced and is for other kinds.
    pub fn admit(self, caller: &Caller) -> Result<(), Error> {
        let Some(refusal) = self.refusal else {
            return Ok(());
        };
        let admitted = match self.access {
            Access::Open => true,
            Access::Header(kinds) | Access::Ticket(kinds) | Access::NoHeader(kinds) => {
                kinds.iter().any(|kind| kind.is_shown_by(caller))
            }
        };
        if admitted {
            Ok(())
        } else {
            Err(Error::forbidden(refusal))
        }
    }
}

impl Route {
    pub const fn row(&self) -> Row {
        match self {
            Self::Addresses
            | Self::EndSession(_)
            | Self::EndStarting(_)
            | Self::TakeImage(_)
            | Self::Initiative(_)
            | Self::Start
            | Self::StartSignal
            | Self::Directories
            | Self::Board
            | Self::RequestDeploy => Row::DEVICE,
            Self::Register(_) | Self::NameInitiative(_) => Row::SESSION,
            Self::Usage => Row::DEVICE_OR_OWNER,
            Self::Cleanup => Row::OWNER.enforced(
                "cleanup is not answered on the port; run `agent-board cleanup` on the board's \
                 computer",
            ),
            Self::Push(route) => route.row(),
            Self::Locked(route) => route.row(),
        }
    }
}

impl PushRoute {
    const fn row(self) -> Row {
        match self {
            Self::State | Self::Subscribe | Self::Check | Self::Forget => Row::DEVICE,
            Self::Host | Self::Remove | Self::Test => Row::OWNER,
        }
    }
}

impl LockedRoute {
    const fn row(&self) -> Row {
        match self {
            Self::SetUserInput(..) | Self::StartedSession(_) => Row::DEVICE,
            Self::Session(_)
            | Self::PatchItem(..)
            | Self::MarkDoneByAgent(..)
            | Self::Finish(_)
            | Self::DeclareDeployments(_)
            | Self::Deployments(_)
            | Self::AddDeployment(_)
            | Self::SetDeploymentState(..)
            | Self::ReportDeploymentRun(..)
            | Self::SetDeploymentNote(..)
            | Self::TakeEvent(_) => Row::SESSION,
            // A session archives its own tab.
            Self::GetDeployRequest | Self::SetArchived(_) => Row::SESSION_OR_DEVICE,
            Self::Shutdown => Row::OWNER,
        }
    }
}

/// What a GET is answered with that is no [`Route`], but for the terminals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fixed {
    Page,
    ServiceWorker,
    Userscript,
    /// Any other file of the page build.
    PageFile,
    Health,
    QrCode,
}

impl Fixed {
    /// What stands at `path`: a [`Fixed::PageFile`], if there is one, for every address that has no
    /// name here.
    pub fn at(path: &str) -> Self {
        match path {
            "/" => Self::Page,
            "/service-worker.js" => Self::ServiceWorker,
            "/deploy-hub.user.js" => Self::Userscript,
            "/health" => Self::Health,
            "/api/qr" => Self::QrCode,
            _ => Self::PageFile,
        }
    }

    pub const fn row(self) -> Row {
        match self {
            Self::Page | Self::ServiceWorker | Self::Userscript | Self::PageFile | Self::Health => {
                Row::OPEN
            }
            Self::QrCode => Row::stated(Access::NoHeader(&[CallerKind::Device])),
        }
    }
}

/// A terminal that a page opens a WebSocket to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Terminal {
    OfSession,
    OfStartingSession,
}

impl Terminal {
    pub const fn row(self) -> Row {
        match self {
            Self::OfSession | Self::OfStartingSession => {
                Row::stated(Access::Ticket(&[CallerKind::Device]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use axum::extract::ConnectInfo;
    use axum::http::{Method, Request, StatusCode};

    use super::*;
    use crate::assets;
    use crate::caller::OwnersChannel;
    use crate::routes::{starting_terminal, terminal_session};

    const PORT: u16 = 7433;

    fn row_of(method: &Method, path: &str) -> Row {
        Route::parse(method, path).expect(path).row()
    }

    fn caller(on_owners_channel: bool) -> Caller {
        let request = Request::builder()
            .header("Host", "127.0.0.1:7433")
            .extension(ConnectInfo(SocketAddr::from((Ipv4Addr::LOCALHOST, 47434))));
        let request = if on_owners_channel {
            request.extension(OwnersChannel)
        } else {
            request
        };
        Caller::of(&request.body(()).unwrap().into_parts().0, PORT)
    }

    #[test]
    fn every_route_is_for_the_kinds_the_table_names() {
        let (get, post, patch) = (Method::GET, Method::POST, Method::PATCH);
        let device: &[(&Method, &str)] = &[
            (&get, "/api/addresses"),
            (&post, "/api/sessions/s/ending"),
            (&post, "/api/sessions/s/images"),
            (&get, "/api/sessions/s/initiative"),
            (&post, "/api/sessions/s/items/i/user"),
            (&post, "/api/start"),
            (&get, "/api/start"),
            (&get, "/api/start/app"),
            (&post, "/api/start/app/ending"),
            (&get, "/api/directories"),
            (&get, "/api/board"),
            (&post, "/api/deploy-requests"),
            (&get, "/api/push"),
            (&post, "/api/push/subscriptions"),
            (&post, "/api/push/subscriptions/check"),
            (&post, "/api/push/subscriptions/forget"),
        ];
        let session: &[(&Method, &str)] = &[
            (&post, "/api/sessions/s/registration"),
            (&post, "/api/sessions/s/events"),
            (&post, "/api/sessions/s/finished"),
            (&post, "/api/sessions/s/initiative"),
            (&get, "/api/sessions/s/deployments"),
            (&post, "/api/sessions/s/deployments"),
            (&post, "/api/sessions/s/deployments/hub"),
            (&post, "/api/sessions/s/deployments/d/state"),
            (&post, "/api/sessions/s/deployments/d/run"),
            (&post, "/api/sessions/s/deployments/d/note"),
            (&get, "/api/sessions/s"),
            (&patch, "/api/sessions/s/items/i"),
            (&post, "/api/sessions/s/items/i/done"),
        ];
        let session_or_device: &[(&Method, &str)] = &[
            (&get, "/api/deploy-requests"),
            (&post, "/api/sessions/s/archived"),
        ];
        let owner: &[(&Method, &str)] = &[
            (&post, "/api/shutdown"),
            (&get, "/api/push/host"),
            (&post, "/api/push/subscriptions/remove"),
            (&post, "/api/push/test"),
        ];
        for (row, routes) in [
            (Row::DEVICE, device),
            (Row::SESSION, session),
            (Row::SESSION_OR_DEVICE, session_or_device),
            (Row::OWNER, owner),
            (Row::DEVICE_OR_OWNER, &[(&get, "/api/usage")]),
        ] {
            for (method, path) in routes {
                assert_eq!(row_of(method, path), row, "{method} {path}");
            }
        }
        let cleanup = row_of(&post, "/api/cleanup");
        assert_eq!(cleanup.access, Row::OWNER.access);
        assert!(cleanup.refusal.is_some());
    }

    #[test]
    fn everything_outside_the_routes_that_has_a_row_is_there() {
        for (path, fixed) in [
            ("/service-worker.js", Fixed::ServiceWorker),
            ("/deploy-hub.user.js", Fixed::Userscript),
            ("/manifest.webmanifest", Fixed::PageFile),
        ] {
            assert_eq!(Fixed::at(path), fixed, "{path}");
            assert!(assets::file(path).is_some(), "{path}");
            assert_eq!(fixed.row(), Row::OPEN, "{path}");
        }
        assert_eq!(Fixed::at("/"), Fixed::Page);
        assert!(assets::page().is_ok());
        assert_eq!(Fixed::Page.row(), Row::OPEN);
        assert_eq!(Fixed::at("/health").row(), Row::OPEN);
        assert_eq!(
            Fixed::at("/api/qr").row().access,
            Access::NoHeader(&[CallerKind::Device])
        );
        assert!(terminal_session(&Method::GET, "/api/sessions/s/terminal").is_some());
        assert!(starting_terminal(&Method::GET, "/api/start/app/terminal").is_some());
        for terminal in [Terminal::OfSession, Terminal::OfStartingSession] {
            assert_eq!(terminal.row().access, Access::Ticket(&[CallerKind::Device]));
        }
    }

    #[test]
    fn a_row_that_is_not_enforced_lets_every_caller_through() {
        for row in [Row::OPEN, Row::SESSION, Row::DEVICE, Row::OWNER] {
            for on_owners_channel in [false, true] {
                assert!(row.admit(&caller(on_owners_channel)).is_ok(), "{row:?}");
            }
        }
    }

    #[test]
    fn an_enforced_row_for_the_owner_is_for_the_owners_channel_alone() {
        let row = Row::OWNER.enforced("not here");

        assert!(row.admit(&caller(true)).is_ok());
        let error = row.admit(&caller(false)).unwrap_err();
        assert_eq!(
            error.reply(),
            Some((StatusCode::FORBIDDEN, "not here".to_owned()))
        );
        assert!(
            Row::DEVICE
                .enforced("not here")
                .admit(&caller(true))
                .is_err()
        );
        assert!(Row::OPEN.enforced("").admit(&caller(false)).is_ok());
    }
}
