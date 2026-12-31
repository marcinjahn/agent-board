//! The table of the kinds of caller: which of them each thing the board serves is for.
//!
//! The table says more than is enforced. Each row says how far it is: one that is not only states
//! whom the thing is for and is served to anyone who can reach the board, and some refuse a
//! session alone.

use board_core::deploy_queue::KEYLESS;
use serde::Serialize;

use crate::caller::{Caller, Credential};
use crate::error::Error;
use crate::routes::{DeviceRoute, LockedRoute, PushRoute, Route};

/// A kind of caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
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
    /// The kind that a request shows itself to be of, by its credential before its channel; `None`
    /// for one that shows nothing. Whether a session key is of a live session is not looked at. A
    /// device token was checked before.
    pub const fn shown_by(caller: &Caller, credential: Credential) -> Option<Self> {
        match credential {
            Credential::SessionKey(_) => Some(Self::Session),
            Credential::DeviceToken(_) => Some(Self::Device),
            Credential::NotRecognised | Credential::None if caller.is_on_owners_channel() => {
                Some(Self::Owner)
            }
            Credential::NotRecognised | Credential::None => None,
        }
    }

    /// The answer to this kind of caller at a thing that is not for it.
    const fn refusal(self) -> &'static str {
        match self {
            Self::Session => "this is not for a session",
            Self::Device => "this is not for a paired device",
            Self::Owner => "this is for a paired device only",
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

/// Who is let through to a thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Enforcement {
    /// Everyone. The row only states whom the thing is for.
    None,
    /// Everyone but a session, whatever its channel; also a caller that shows nothing.
    RefusesSessions,
    /// Whoever is on the owner's channel, whatever credential they show. Others get this answer.
    OwnersChannel(&'static str),
    /// The kinds of the row, by what the request shows.
    Kinds,
    /// As [`Self::Kinds`], and a session only on its own tab, which [`crate::own_tab`] looks at.
    OwnTab,
    /// As [`Self::OwnTab`]. Whoever shows neither a key nor a device token gets this answer: a
    /// session that was started without a key asks like that.
    OwnTabWithKey(&'static str),
}

/// What the table says of one thing the board serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Row {
    access: Access,
    enforcement: Enforcement,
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
    /// For a session that is the deploy hub or says that it is. Its handler looks at which.
    const DEPLOY_HUB: Self = Self {
        enforcement: Enforcement::OwnTabWithKey(KEYLESS),
        ..Self::SESSION
    };

    const fn stated(access: Access) -> Self {
        Self {
            access,
            enforcement: Enforcement::None,
        }
    }

    const fn on_owners_channel_alone(refusal: &'static str) -> Self {
        Self {
            enforcement: Enforcement::OwnersChannel(refusal),
            ..Self::OWNER
        }
    }

    const fn enforced(self) -> Self {
        Self {
            enforcement: Enforcement::Kinds,
            ..self
        }
    }

    const fn refusing_sessions(self) -> Self {
        Self {
            enforcement: Enforcement::RefusesSessions,
            ..self
        }
    }

    const fn of_own_tab(self) -> Self {
        Self {
            enforcement: Enforcement::OwnTab,
            ..self
        }
    }

    /// Whether a session is let through only on its own tab.
    pub const fn is_of_own_tab_alone(self) -> bool {
        matches!(
            self.enforcement,
            Enforcement::OwnTab | Enforcement::OwnTabWithKey(_)
        )
    }

    /// Lets the request of `caller` with `credential` through, unless the row is enforced and is
    /// for others.
    pub fn admit(self, caller: &Caller, credential: Credential) -> Result<(), Error> {
        match self.enforcement {
            Enforcement::None => Ok(()),
            Enforcement::RefusesSessions => match CallerKind::shown_by(caller, credential) {
                Some(session @ CallerKind::Session) => Err(Error::forbidden(session.refusal())),
                _ => Ok(()),
            },
            Enforcement::OwnersChannel(_) if caller.is_on_owners_channel() => Ok(()),
            Enforcement::OwnersChannel(refusal) => Err(Error::forbidden(refusal)),
            Enforcement::OwnTabWithKey(refusal)
                if matches!(credential, Credential::None | Credential::NotRecognised) =>
            {
                Err(Error::forbidden(refusal))
            }
            Enforcement::Kinds | Enforcement::OwnTab | Enforcement::OwnTabWithKey(_) => {
                self.admit_kind(CallerKind::shown_by(caller, credential))
            }
        }
    }

    /// Whether the row is for a caller that shows itself to be of the kind `shown`, whether or not
    /// it is enforced.
    pub fn admits_kind(self, shown: Option<CallerKind>) -> bool {
        self.admit_kind(shown).is_ok()
    }

    /// The kinds the row is for; none for one that is for anyone.
    pub const fn kinds(self) -> &'static [CallerKind] {
        match self.access {
            Access::Open => &[],
            Access::Header(kinds) | Access::Ticket(kinds) | Access::NoHeader(kinds) => kinds,
        }
    }

    pub const fn is_open(self) -> bool {
        matches!(self.access, Access::Open)
    }

    pub const fn takes_ticket(self) -> bool {
        matches!(self.access, Access::Ticket(_))
    }

    fn admit_kind(self, shown: Option<CallerKind>) -> Result<(), Error> {
        let kinds = match self.access {
            Access::Open => return Ok(()),
            Access::Header(kinds) | Access::Ticket(kinds) | Access::NoHeader(kinds) => kinds,
        };
        match shown {
            Some(kind) if kinds.contains(&kind) => Ok(()),
            Some(kind) => Err(Error::forbidden(kind.refusal())),
            None => Err(Error::unauthorized(match kinds {
                [CallerKind::Session] => "this needs the session key of a session",
                _ => "this needs the device token of a paired device",
            })),
        }
    }
}

impl Route {
    pub const fn row(&self) -> Row {
        match self {
            Self::Addresses
            | Self::Machine
            | Self::EndSession(_)
            | Self::EndStarting(_)
            | Self::TakeImage(_)
            | Self::Initiative(_)
            | Self::StartSignal
            | Self::Directories
            | Self::Board => Row::DEVICE,
            Self::Register(_) | Self::NameInitiative(_) | Self::TakeEvent(_) => Row::SESSION,
            Self::Start => Row::DEVICE.refusing_sessions(),
            Self::ResumedStart(_)
            | Self::OpenWindow(_)
            | Self::Pause(_)
            | Self::Resume(_)
            | Self::PauseAll
            | Self::SetTag(_)
            | Self::Deploy(_) => Row::DEVICE_OR_OWNER.refusing_sessions(),
            Self::Usage
            | Self::SessionControls
            | Self::TaskTimeline { .. }
            | Self::PhaseAgents { .. }
            | Self::TaskChanges { .. }
            | Self::TaskChangedFile { .. }
            | Self::PhaseChanges { .. }
            | Self::PhaseChangedFile { .. } => Row::DEVICE_OR_OWNER,
            Self::Callers => Row::OWNER.enforced(),
            Self::Cleanup => Row::on_owners_channel_alone(
                "cleanup is not answered on the port; run `agent-board cleanup` on the board's \
                 computer",
            ),
            Self::Push(route) => route.row(),
            Self::Devices(route) => route.row(),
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

impl DeviceRoute {
    const fn row(self) -> Row {
        match self {
            Self::MakeCode | Self::List | Self::Revoke => Row::DEVICE_OR_OWNER.enforced(),
            // The pairing code in the request is the credential.
            Self::Redeem => Row::OPEN,
            Self::MakeTicket => Row::DEVICE.enforced(),
        }
    }
}

impl LockedRoute {
    const fn row(&self) -> Row {
        match self {
            Self::SetUserInput(..) | Self::StartedSession(_) => Row::DEVICE,
            // It is typed as the user's own words, which no agent may write.
            Self::SendMessage(_) => Row::DEVICE.refusing_sessions(),
            Self::Session(_)
            | Self::PatchItem(..)
            | Self::MarkDoneByAgent(..)
            | Self::Finish(_) => Row::SESSION,
            Self::DeclareDeployments(_)
            | Self::Deployments(_)
            | Self::Deployment(..)
            | Self::AddDeployment(_)
            | Self::SetDeploymentState(..)
            | Self::ReportDeploymentRun(..)
            | Self::SetDeploymentNote(..)
            | Self::HoldDeployment(..) => Row::DEPLOY_HUB,
            // One tells of what other sessions have, the other has the board type to a session, so
            // both are enforced although most things for a session are not.
            Self::PullDeployments(_) | Self::DeploymentWaits(_) => Row::SESSION.of_own_tab(),
            // A session archives its own tab.
            Self::GetDeployRequest | Self::SetArchived(_) => Row::SESSION_OR_DEVICE,
            Self::Item(..) | Self::DismissWindowNotice(_) | Self::Waiting => Row::DEVICE_OR_OWNER,
            Self::SetSilenced(_) | Self::Deploys => Row::DEVICE_OR_OWNER.refusing_sessions(),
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

    pub const fn pattern(self) -> &'static str {
        match self {
            Self::Page => "GET /",
            Self::ServiceWorker => "GET /service-worker.js",
            Self::Userscript => "GET /deploy-hub.user.js",
            Self::PageFile => "GET <page file>",
            Self::Health => "GET /health",
            Self::QrCode => "GET /api/qr",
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
    pub const fn pattern(self) -> &'static str {
        match self {
            Self::OfSession => "GET /api/sessions/<sid>/terminal",
            Self::OfStartingSession => "GET /api/start/<name>/terminal",
        }
    }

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
    use board_session_host::secret::{DeviceToken, SessionKey};

    use super::*;
    use crate::assets;
    use crate::caller::OwnersChannel;
    use crate::routes::{starting_terminal, terminal_session};

    const PORT: u16 = 7433;

    fn row_of(method: &Method, path: &str) -> Row {
        Route::parse(method, path).expect(path).row()
    }

    fn credentials() -> [Credential; 4] {
        [
            Credential::None,
            Credential::NotRecognised,
            Credential::SessionKey(SessionKey::shown("abs_example").unwrap().digest()),
            Credential::DeviceToken(DeviceToken::shown("abd_example").unwrap().digest()),
        ]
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
    #[expect(clippy::too_many_lines, reason = "one table of every route")]
    fn every_route_is_for_the_kinds_the_table_names() {
        let (get, post, patch) = (Method::GET, Method::POST, Method::PATCH);
        let device: &[(&Method, &str)] = &[
            (&get, "/api/addresses"),
            (&get, "/api/machine"),
            (&post, "/api/sessions/s/ending"),
            (&post, "/api/sessions/s/images"),
            (&get, "/api/sessions/s/initiative"),
            (&post, "/api/sessions/s/items/i/user"),
            (&get, "/api/start"),
            (&get, "/api/start/app"),
            (&post, "/api/start/app/ending"),
            (&get, "/api/directories"),
            (&get, "/api/board"),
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
            (
                Row::DEVICE_OR_OWNER,
                &[
                    (&get, "/api/usage"),
                    (&get, "/api/waiting"),
                    (&get, "/api/sessions/s/items/i"),
                    (&post, "/api/sessions/s/window-notice"),
                    (&get, "/api/session-controls"),
                    (&get, "/api/sessions/s/initiative/phases/1/tasks/2/timeline"),
                    (&get, "/api/sessions/s/initiative/phases/1/agents"),
                    (&get, "/api/sessions/s/initiative/phases/1/tasks/2/changes"),
                    (
                        &get,
                        "/api/sessions/s/initiative/phases/1/tasks/2/changes/file",
                    ),
                    (&get, "/api/sessions/s/initiative/phases/1/changes"),
                    (&get, "/api/sessions/s/initiative/phases/1/changes/file"),
                ],
            ),
            (
                Row::DEVICE.refusing_sessions(),
                &[(&post, "/api/start"), (&post, "/api/sessions/s/messages")],
            ),
            (
                Row::DEVICE_OR_OWNER.refusing_sessions(),
                &[
                    (&post, "/api/sessions/s/resumed-start"),
                    (&post, "/api/sessions/s/window"),
                    (&post, "/api/sessions/s/pause"),
                    (&post, "/api/sessions/s/resume"),
                    (&post, "/api/pauses"),
                    (&post, "/api/sessions/s/silenced"),
                    (&post, "/api/sessions/s/tag"),
                    (&get, "/api/deploys"),
                    (&post, "/api/deploy-requests"),
                    (&post, "/api/deploys/d/note"),
                    (&post, "/api/deploys/d/go-on"),
                    (&post, "/api/deploys/d/call-off"),
                    (&post, "/api/deploys/d/resend"),
                    (&post, "/api/deploys/hub/accept"),
                    (&post, "/api/deploys/hub/start"),
                ],
            ),
            (
                Row::DEPLOY_HUB,
                &[
                    (&get, "/api/sessions/s/deployments"),
                    (&post, "/api/sessions/s/deployments"),
                    (&post, "/api/sessions/s/deployments/hub"),
                    (&get, "/api/sessions/s/deployments/d"),
                    (&post, "/api/sessions/s/deployments/d/state"),
                    (&post, "/api/sessions/s/deployments/d/run"),
                    (&post, "/api/sessions/s/deployments/d/note"),
                    (&post, "/api/sessions/s/deployments/d/hold"),
                ],
            ),
            (Row::OWNER.enforced(), &[(&get, "/api/callers")]),
            (
                Row::SESSION.of_own_tab(),
                &[
                    (&get, "/api/sessions/s/pull-deployments"),
                    (&post, "/api/sessions/s/deployment-waits"),
                ],
            ),
            (
                Row::DEVICE_OR_OWNER.enforced(),
                &[
                    (&post, "/api/pairing-codes"),
                    (&get, "/api/devices"),
                    (&post, "/api/devices/revoke"),
                ],
            ),
            (Row::DEVICE.enforced(), &[(&post, "/api/terminal-tickets")]),
            (Row::OPEN, &[(&post, "/api/pairing-codes/redeem")]),
        ] {
            for (method, path) in routes {
                assert_eq!(row_of(method, path), row, "{method} {path}");
            }
        }
        let cleanup = row_of(&post, "/api/cleanup");
        assert_eq!(cleanup.access, Row::OWNER.access);
        assert!(matches!(cleanup.enforcement, Enforcement::OwnersChannel(_)));
    }

    #[test]
    fn the_waiting_summary_is_for_a_device_and_the_owner_and_for_no_session() {
        let row = row_of(&Method::GET, "/api/waiting");

        assert!(row.admits_kind(Some(CallerKind::Device)));
        assert!(row.admits_kind(Some(CallerKind::Owner)));
        assert!(!row.admits_kind(Some(CallerKind::Session)));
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
            for credential in credentials() {
                for on_owners_channel in [false, true] {
                    let caller = caller(on_owners_channel);
                    assert!(row.admit(&caller, credential).is_ok(), "{row:?}");
                }
            }
        }
    }

    #[test]
    fn a_row_that_refuses_sessions_lets_every_other_caller_through() {
        let [none, not_recognised, session, device] = credentials();
        let row = Row::DEVICE.refusing_sessions();

        for on_owners_channel in [false, true] {
            let caller = caller(on_owners_channel);
            for credential in [none, not_recognised, device] {
                assert!(row.admit(&caller, credential).is_ok(), "{credential:?}");
            }
            let error = row.admit(&caller, session).unwrap_err();
            assert_eq!(
                error.reply(),
                Some((
                    StatusCode::FORBIDDEN,
                    "this is not for a session".to_owned()
                ))
            );
        }
    }

    #[test]
    fn a_deploy_hub_without_a_key_is_told_so_on_either_channel() {
        let [none, not_recognised, ..] = credentials();
        assert!(Row::DEPLOY_HUB.is_of_own_tab_alone());

        for on_owners_channel in [false, true] {
            for credential in [none, not_recognised] {
                let error = Row::DEPLOY_HUB
                    .admit(&caller(on_owners_channel), credential)
                    .unwrap_err();
                assert_eq!(
                    error.reply(),
                    Some((StatusCode::FORBIDDEN, KEYLESS.to_owned()))
                );
            }
        }
    }

    #[test]
    fn a_row_for_the_owners_channel_alone_goes_by_the_channel_and_no_credential() {
        let row = Row::on_owners_channel_alone("not here");

        for credential in credentials() {
            assert!(row.admit(&caller(true), credential).is_ok());
            let error = row.admit(&caller(false), credential).unwrap_err();
            assert_eq!(
                error.reply(),
                Some((StatusCode::FORBIDDEN, "not here".to_owned()))
            );
        }
    }

    #[test]
    fn an_enforced_row_goes_by_the_credential_and_then_by_the_channel() {
        let (unauthorized, forbidden) = (StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN);
        let [none, not_recognised, session, device] = credentials();
        let device_or_owner = Row::DEVICE_OR_OWNER.enforced();
        let device_only = Row::DEVICE.enforced();
        for (row, on_owners_channel, credential, refusal) in [
            (device_or_owner, false, none, Some(unauthorized)),
            (device_or_owner, false, not_recognised, Some(unauthorized)),
            (device_or_owner, false, session, Some(forbidden)),
            (device_or_owner, false, device, None),
            (device_or_owner, true, none, None),
            (device_or_owner, true, session, Some(forbidden)),
            (device_or_owner, true, device, None),
            (device_only, false, none, Some(unauthorized)),
            (device_only, false, device, None),
            (device_only, true, none, Some(forbidden)),
            (device_only, true, session, Some(forbidden)),
            (Row::OPEN.enforced(), false, none, None),
            (Row::SESSION.of_own_tab(), false, none, Some(unauthorized)),
            (Row::SESSION.of_own_tab(), false, device, Some(forbidden)),
            (Row::SESSION.of_own_tab(), true, none, Some(forbidden)),
            (Row::SESSION.of_own_tab(), false, session, None),
            (Row::DEPLOY_HUB, false, device, Some(forbidden)),
            (Row::DEPLOY_HUB, false, session, None),
        ] {
            let admitted = row.admit(&caller(on_owners_channel), credential);
            let status = admitted
                .err()
                .and_then(|error| error.reply())
                .map(|(status, _)| status);
            assert_eq!(
                status, refusal,
                "{row:?} {on_owners_channel} {credential:?}"
            );
        }
    }
}
