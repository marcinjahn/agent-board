//! The route table.
//!
//! The routes are an explicit dispatch on the method and the raw path, not axum's router. That
//! one answers 405 for a known path with another method and decodes the parameters of a path,
//! while the board answers 404 for the first and matches ids undecoded.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use axum::http::{HeaderMap, Method};
use serde_json::Value;

use crate::caller::{Caller, Credential};
use crate::error::Error;
use crate::handlers;
use crate::state::{AppState, Locked};
use crate::typed_delivery;
use board_core::board::Fields;
use board_core::id::is_valid_id;
use board_core::task_activity::TaskId;
use board_session_host::socket_dir::SessionName;

/// A session or item id, as [`is_valid_id`] defines it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Id(String);

impl Id {
    pub fn parse(segment: &str) -> Option<Self> {
        is_valid_id(segment).then(|| Self(segment.to_owned()))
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
    /// Reads the record of the listen addresses, which the board lock does not guard.
    Addresses,
    /// Reads the last reading of the usage, which the board lock does not guard.
    Usage,
    /// Reads what is kept of the machine's CPU and memory, which the board lock does not guard.
    Machine,
    /// Reads the record of who called, which the board lock does not guard.
    Callers,
    /// A session's registration report, which asks the session hosts before it takes the board
    /// lock.
    Register(Id),
    /// A request to end a controllable session, which is answered at once and ended without the
    /// board lock.
    EndSession(Id),
    /// A request to end a starting session, answered and carried out as [`Route::EndSession`] is.
    EndStarting(SessionName),
    /// A request to start an ended session again, whose files are looked at without the board lock
    /// and which is started as [`Route::Start`] starts one.
    ResumedStart(Id),
    /// A request for a terminal window on a running session, opened as [`Route::Start`] opens one.
    OpenWindow(Id),
    /// Which sessions a page may offer to pause or to start again. The directories are looked at
    /// after the board lock is given back.
    SessionControls,
    /// A pause of a session, whose session host is asked without the board lock before it is
    /// recorded.
    Pause(Id),
    /// The end of a pause, asked for as [`Route::Pause`] is.
    Resume(Id),
    /// A pause of every session at work, whose session hosts are asked without the board lock.
    PauseAll,
    /// The session tag of a session, which its session host is told after the board lock is given
    /// back.
    SetTag(Id),
    /// What a session's hook tells, which may start a typed delivery.
    TakeEvent(Id),
    /// An image for a controllable session, which is checked and stored without the board lock.
    TakeImage(Id),
    /// The plan of the initiative a session names, whose files are looked at without the board lock.
    Initiative(Id),
    /// The timeline of a task of that plan, read as the plan is.
    TaskTimeline {
        sid: Id,
        task: TaskId,
    },
    /// The number of agents of a phase of that plan, read as the plan is.
    PhaseAgents {
        sid: Id,
        phase: String,
    },
    /// The changes of a task of that plan, whose repository is read without the board lock.
    TaskChanges {
        sid: Id,
        task: TaskId,
    },
    /// One file of those changes.
    TaskChangedFile {
        sid: Id,
        task: TaskId,
    },
    /// The changes of a phase of that plan, read as those of a task are.
    PhaseChanges {
        sid: Id,
        phase: String,
    },
    /// One file of those changes.
    PhaseChangedFile {
        sid: Id,
        phase: String,
    },
    /// A session naming its initiative directory or taking it back. The directory is checked before
    /// the board lock is taken.
    NameInitiative(Id),
    /// A request to start a session, which runs one start at a time on a lock of its own.
    Start,
    /// A question whether sessions can be started, which takes no lock.
    StartSignal,
    /// A listing of the directories in a directory, which the board lock does not guard.
    Directories,
    /// Every session, which asks the session hosts of the remembered starts before it takes the
    /// board lock.
    Board,
    /// A listing or removal of what is kept for gone sessions, which asks the session hosts before
    /// it takes the board lock.
    Cleanup,
    /// What the user asks of the deploy queue. A line it makes due is typed into the deploy hub's
    /// session after the board lock is given back.
    Deploy(DeployRoute),
    /// Push notifications, which the board lock does not guard.
    Push(PushRoute),
    /// The paired devices, which the board lock does not guard.
    Devices(DeviceRoute),
    Locked(LockedRoute),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PushRoute {
    /// Whether push notifications are on, and whether the device that asks can subscribe.
    State,
    /// A device subscribing itself, which this machine never can.
    Subscribe,
    /// Whether an endpoint is held, changing its switches if the request names any.
    Check,
    /// The end of the subscription at an endpoint.
    Forget,
    /// The state and every subscription, for this machine only.
    Host,
    /// The end of a subscription named by its id, for this machine only.
    Remove,
    /// A test notification, for this machine only.
    Test,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceRoute {
    /// A new pairing code.
    MakeCode,
    /// A pairing code given for a device token.
    Redeem,
    List,
    /// The end of the device of a name.
    Revoke,
    /// A new terminal ticket for the device that asks.
    MakeTicket,
}

/// A write of the user to the deploy queue. An id is that of a queue entry.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DeployRoute {
    /// A pull request to deploy.
    Request,
    /// The deploy note of an entry.
    SetNote(Id),
    /// The end of a hold.
    GoOn(Id),
    CallOff(Id),
    /// A line that was typed and not confirmed, to be typed once more.
    Resend(Id),
    /// A session that said it is the deploy hub, to be the accepted one.
    AcceptHub,
    /// A fresh deploy hub, unless one lives or comes up.
    StartHub,
}

/// A route that runs under the board-write lock.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LockedRoute {
    Session(Id),
    Item(Id, Id),
    PatchItem(Id, Id),
    SetUserInput(Id, Id),
    MarkDoneByAgent(Id, Id),
    /// Takes a message the user wrote in the session's message box.
    SendMessage(Id),
    SetArchived(Id),
    DismissWindowNotice(Id),
    Finish(Id),
    GetDeployRequest,
    /// The whole deploy queue, its hub and what sessions offer for it.
    Deploys,
    DeclareDeployments(Id),
    Deployments(Id),
    /// The deployments of pull requests, for the session that waits for them.
    PullDeployments(Id),
    /// What the session waits to be told about a pull request, made or taken back.
    DeploymentWaits(Id),
    AddDeployment(Id),
    /// One deployment as its hub reads it, with the deploy note.
    Deployment(Id, Id),
    SetDeploymentState(Id, Id),
    ReportDeploymentRun(Id, Id),
    SetDeploymentNote(Id, Id),
    HoldDeployment(Id, Id),
    Shutdown,
    SetSilenced(Id),
    /// Where the session host of this name, as the request gave it, stands.
    StartedSession(String),
    /// The waiting summary, made without asking a session host.
    Waiting,
}

impl Route {
    /// The route for the method and the raw path, which is matched as it was sent. `None` for a
    /// path that is none of the routes, and for a known one with another method.
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        let segments: Vec<&str> = path.strip_prefix("/api/")?.split('/').collect();
        let locked = match (method.as_str(), segments.as_slice()) {
            ("GET", ["addresses"]) => return Some(Self::Addresses),
            ("GET", ["usage"]) => return Some(Self::Usage),
            ("GET", ["machine"]) => return Some(Self::Machine),
            ("GET", ["callers"]) => return Some(Self::Callers),
            ("POST", ["sessions", sid, "registration"]) => {
                return Some(Self::Register(Id::parse(sid)?));
            }
            ("POST", ["sessions", sid, "ending"]) => {
                return Some(Self::EndSession(Id::parse(sid)?));
            }
            ("POST", ["sessions", sid, "resumed-start"]) => {
                return Some(Self::ResumedStart(Id::parse(sid)?));
            }
            ("POST", ["sessions", sid, "window"]) => {
                return Some(Self::OpenWindow(Id::parse(sid)?));
            }
            ("GET", ["session-controls"]) => return Some(Self::SessionControls),
            ("POST", ["sessions", sid, "pause"]) => return Some(Self::Pause(Id::parse(sid)?)),
            ("POST", ["sessions", sid, "resume"]) => return Some(Self::Resume(Id::parse(sid)?)),
            ("POST", ["pauses"]) => return Some(Self::PauseAll),
            ("POST", ["sessions", sid, "tag"]) => return Some(Self::SetTag(Id::parse(sid)?)),
            ("POST", ["sessions", sid, "events"]) => {
                return Some(Self::TakeEvent(Id::parse(sid)?));
            }
            ("POST", ["sessions", sid, "images"]) => {
                return Some(Self::TakeImage(Id::parse(sid)?));
            }
            (method, ["sessions", sid, "initiative", rest @ ..]) => {
                return Self::parse_initiative(method, Id::parse(sid)?, rest);
            }
            ("POST", ["start"]) => return Some(Self::Start),
            ("POST", ["start", name, "ending"]) => {
                return Some(Self::EndStarting(name.parse().ok()?));
            }
            ("GET", ["start"]) => return Some(Self::StartSignal),
            ("GET", ["directories"]) => return Some(Self::Directories),
            ("GET", ["board"]) => return Some(Self::Board),
            ("POST", ["cleanup"]) => return Some(Self::Cleanup),
            ("POST", ["deploy-requests"]) => return Some(Self::Deploy(DeployRoute::Request)),
            ("POST", ["deploys", rest @ ..]) => {
                return DeployRoute::parse(rest).map(Self::Deploy);
            }
            (method, ["push", rest @ ..]) => {
                return PushRoute::parse(method, rest).map(Self::Push);
            }
            ("POST", ["pairing-codes"]) => return Some(Self::Devices(DeviceRoute::MakeCode)),
            ("POST", ["pairing-codes", "redeem"]) => {
                return Some(Self::Devices(DeviceRoute::Redeem));
            }
            ("GET", ["devices"]) => return Some(Self::Devices(DeviceRoute::List)),
            ("POST", ["devices", "revoke"]) => return Some(Self::Devices(DeviceRoute::Revoke)),
            ("POST", ["terminal-tickets"]) => {
                return Some(Self::Devices(DeviceRoute::MakeTicket));
            }
            ("GET", ["sessions", sid]) => LockedRoute::Session(Id::parse(sid)?),
            ("GET", ["sessions", sid, "items", item]) => {
                LockedRoute::Item(Id::parse(sid)?, Id::parse(item)?)
            }
            ("PATCH", ["sessions", sid, "items", item]) => {
                LockedRoute::PatchItem(Id::parse(sid)?, Id::parse(item)?)
            }
            ("POST", ["sessions", sid, "items", item, "user"]) => {
                LockedRoute::SetUserInput(Id::parse(sid)?, Id::parse(item)?)
            }
            ("POST", ["sessions", sid, "items", item, "done"]) => {
                LockedRoute::MarkDoneByAgent(Id::parse(sid)?, Id::parse(item)?)
            }
            ("POST", ["sessions", sid, "messages"]) => LockedRoute::SendMessage(Id::parse(sid)?),
            ("POST", ["sessions", sid, "archived"]) => LockedRoute::SetArchived(Id::parse(sid)?),
            ("POST", ["sessions", sid, "window-notice"]) => {
                LockedRoute::DismissWindowNotice(Id::parse(sid)?)
            }
            ("POST", ["sessions", sid, "finished"]) => LockedRoute::Finish(Id::parse(sid)?),
            ("POST", ["sessions", sid, "silenced"]) => LockedRoute::SetSilenced(Id::parse(sid)?),
            ("GET", ["sessions", sid, "pull-deployments"]) => {
                LockedRoute::PullDeployments(Id::parse(sid)?)
            }
            ("POST", ["sessions", sid, "deployment-waits"]) => {
                LockedRoute::DeploymentWaits(Id::parse(sid)?)
            }
            (method, ["sessions", sid, "deployments", rest @ ..]) => {
                LockedRoute::parse_deployments(method, Id::parse(sid)?, rest)?
            }
            ("GET", ["deploy-requests"]) => LockedRoute::GetDeployRequest,
            ("GET", ["deploys"]) => LockedRoute::Deploys,
            ("POST", ["shutdown"]) => LockedRoute::Shutdown,
            ("GET", ["start", name]) => LockedRoute::StartedSession((*name).to_owned()),
            ("GET", ["waiting"]) => LockedRoute::Waiting,
            _ => return None,
        };
        Some(Self::Locked(locked))
    }

    /// The route for the `rest` of a path below the initiative of the session `sid`.
    fn parse_initiative(method: &str, sid: Id, rest: &[&str]) -> Option<Self> {
        match (method, rest) {
            ("GET", []) => Some(Self::Initiative(sid)),
            ("POST", []) => Some(Self::NameInitiative(sid)),
            ("GET", ["phases", phase, "tasks", task, rest @ ..]) => {
                let task = TaskId::new(decoded(phase)?, decoded(task)?);
                match rest {
                    ["timeline"] => Some(Self::TaskTimeline { sid, task }),
                    ["changes"] => Some(Self::TaskChanges { sid, task }),
                    ["changes", "file"] => Some(Self::TaskChangedFile { sid, task }),
                    _ => None,
                }
            }
            ("GET", ["phases", phase, rest @ ..]) => {
                let phase = decoded(phase)?;
                match rest {
                    ["agents"] => Some(Self::PhaseAgents { sid, phase }),
                    ["changes"] => Some(Self::PhaseChanges { sid, phase }),
                    ["changes", "file"] => Some(Self::PhaseChangedFile { sid, phase }),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The route as its method and its path, with a placeholder for each thing a path names.
    pub const fn pattern(&self) -> &'static str {
        match self {
            Self::Addresses => "GET /api/addresses",
            Self::Usage => "GET /api/usage",
            Self::Machine => "GET /api/machine",
            Self::Callers => "GET /api/callers",
            Self::Register(_) => "POST /api/sessions/<sid>/registration",
            Self::EndSession(_) => "POST /api/sessions/<sid>/ending",
            Self::EndStarting(_) => "POST /api/start/<name>/ending",
            Self::ResumedStart(_) => "POST /api/sessions/<sid>/resumed-start",
            Self::OpenWindow(_) => "POST /api/sessions/<sid>/window",
            Self::SessionControls => "GET /api/session-controls",
            Self::Pause(_) => "POST /api/sessions/<sid>/pause",
            Self::Resume(_) => "POST /api/sessions/<sid>/resume",
            Self::PauseAll => "POST /api/pauses",
            Self::SetTag(_) => "POST /api/sessions/<sid>/tag",
            Self::TakeEvent(_) => "POST /api/sessions/<sid>/events",
            Self::TakeImage(_) => "POST /api/sessions/<sid>/images",
            Self::Initiative(_) => "GET /api/sessions/<sid>/initiative",
            Self::TaskTimeline { .. } => {
                "GET /api/sessions/<sid>/initiative/phases/<n>/tasks/<id>/timeline"
            }
            Self::PhaseAgents { .. } => "GET /api/sessions/<sid>/initiative/phases/<n>/agents",
            Self::TaskChanges { .. } => {
                "GET /api/sessions/<sid>/initiative/phases/<n>/tasks/<id>/changes"
            }
            Self::TaskChangedFile { .. } => {
                "GET /api/sessions/<sid>/initiative/phases/<n>/tasks/<id>/changes/file"
            }
            Self::PhaseChanges { .. } => "GET /api/sessions/<sid>/initiative/phases/<n>/changes",
            Self::PhaseChangedFile { .. } => {
                "GET /api/sessions/<sid>/initiative/phases/<n>/changes/file"
            }
            Self::NameInitiative(_) => "POST /api/sessions/<sid>/initiative",
            Self::Start => "POST /api/start",
            Self::StartSignal => "GET /api/start",
            Self::Directories => "GET /api/directories",
            Self::Board => "GET /api/board",
            Self::Cleanup => "POST /api/cleanup",
            Self::Deploy(route) => route.pattern(),
            Self::Push(route) => route.pattern(),
            Self::Devices(route) => route.pattern(),
            Self::Locked(route) => route.pattern(),
        }
    }

    /// The session whose tab a session reads or writes by this route. A registration is not among
    /// them, as it is what gives a session its tab.
    pub const fn tab(&self) -> Option<&Id> {
        match self {
            Self::NameInitiative(sid) | Self::TakeEvent(sid) => Some(sid),
            Self::Locked(route) => route.tab(),
            _ => None,
        }
    }

    /// Serves the request, which showed `credential`. Its work on files runs on threads meant for
    /// blocking, off the async workers.
    pub async fn serve(
        self,
        app: Arc<AppState>,
        input: Fields,
        headers: &HeaderMap,
        caller: Caller,
        credential: Credential,
    ) -> Result<Value, Error> {
        let remote = caller.address();
        match self {
            Self::Addresses => Ok(handlers::addresses::get(&app)),
            Self::Usage => Ok(handlers::usage::get(&app)),
            Self::Machine => Ok(handlers::machine::get(&app)),
            Self::Callers => Ok(handlers::callers::get(&app)),
            Self::Register(sid) => {
                handlers::registration::register(app, sid, &input, credential).await
            }
            Self::EndSession(sid) => handlers::ending::end(app, sid, remote).await,
            Self::EndStarting(name) => handlers::ending::end_starting(app, name, remote).await,
            Self::ResumedStart(sid) => {
                handlers::resumed_start::start(app, sid, input, remote).await
            }
            Self::OpenWindow(sid) => handlers::session_window::open(app, sid, &input, remote).await,
            Self::SessionControls => handlers::resumed_start::session_controls(app).await,
            Self::Pause(sid) => handlers::pause::pause(app, sid, &input).await,
            Self::Resume(sid) => handlers::pause::resume(app, sid, &input).await,
            Self::PauseAll => handlers::pause::pause_all(app, &input).await,
            Self::SetTag(sid) => handlers::sessions::set_tag(app, sid, &input).await,
            Self::TakeEvent(sid) => handlers::events::take(app, sid, &input).await,
            Self::TakeImage(sid) => handlers::images::take(app, sid, input, remote).await,
            Self::Initiative(sid) => handlers::initiative::get(app, sid).await,
            Self::TaskTimeline { sid, task } => {
                handlers::initiative::task_timeline(app, sid, task, &input).await
            }
            Self::PhaseAgents { sid, phase } => {
                handlers::initiative::phase_agents(app, sid, phase).await
            }
            Self::TaskChanges { sid, task } => handlers::task_changes::task(app, sid, task).await,
            Self::TaskChangedFile { sid, task } => {
                handlers::task_changes::task_file(app, sid, task, &input).await
            }
            Self::PhaseChanges { sid, phase } => {
                handlers::task_changes::phase(app, sid, phase).await
            }
            Self::PhaseChangedFile { sid, phase } => {
                handlers::task_changes::phase_file(app, sid, phase, &input).await
            }
            Self::NameInitiative(sid) => handlers::initiative::name(app, sid, &input).await,
            Self::Start => handlers::start::start(app, input, remote).await,
            Self::StartSignal => handlers::start::signal(app).await,
            Self::Directories => {
                tokio::task::spawn_blocking(move || handlers::directories::get(&app, &input))
                    .await?
            }
            Self::Board => handlers::board::get(app, &input).await,
            Self::Cleanup => handlers::cleanup::post(app, input).await,
            Self::Deploy(route) => route.serve(app, input, remote).await,
            Self::Push(route) => route.serve(app, input, headers, caller).await,
            Self::Devices(route) => route.serve(app, input, credential).await,
            Self::Locked(route) => {
                let handed_to = route.may_make_due().cloned();
                let reply = app
                    .with_lock(move |locked| route.run(locked, &input))
                    .await?;
                if let Some(sid) = handed_to {
                    typed_delivery::start(&app, &sid);
                }
                Ok(reply)
            }
        }
    }
}

/// What a segment of a path stands for, its percent escapes decoded once. `None` for a `%` that
/// begins no escape, and for bytes that are not UTF-8.
fn decoded(segment: &str) -> Option<String> {
    let digit = |byte: u8| u8::try_from(char::from(byte).to_digit(16)?).ok();
    let mut bytes = segment.bytes();
    let mut text = Vec::with_capacity(segment.len());
    while let Some(byte) = bytes.next() {
        text.push(match byte {
            b'%' => digit(bytes.next()?)? << 4 | digit(bytes.next()?)?,
            _ => byte,
        });
    }
    String::from_utf8(text).ok()
}

impl PushRoute {
    /// The route for the `rest` of a path below `/api/push`.
    fn parse(method: &str, rest: &[&str]) -> Option<Self> {
        match (method, rest) {
            ("GET", []) => Some(Self::State),
            ("POST", ["subscriptions"]) => Some(Self::Subscribe),
            ("POST", ["subscriptions", "check"]) => Some(Self::Check),
            ("POST", ["subscriptions", "forget"]) => Some(Self::Forget),
            ("GET", ["host"]) => Some(Self::Host),
            ("POST", ["subscriptions", "remove"]) => Some(Self::Remove),
            ("POST", ["test"]) => Some(Self::Test),
            _ => None,
        }
    }

    const fn pattern(self) -> &'static str {
        match self {
            Self::State => "GET /api/push",
            Self::Subscribe => "POST /api/push/subscriptions",
            Self::Check => "POST /api/push/subscriptions/check",
            Self::Forget => "POST /api/push/subscriptions/forget",
            Self::Host => "GET /api/push/host",
            Self::Remove => "POST /api/push/subscriptions/remove",
            Self::Test => "POST /api/push/test",
        }
    }

    async fn serve(
        self,
        app: Arc<AppState>,
        input: Fields,
        headers: &HeaderMap,
        caller: Caller,
    ) -> Result<Value, Error> {
        match self {
            Self::State => handlers::push::get(app, headers, caller).await,
            Self::Subscribe => handlers::push::subscribe(app, input, headers, caller).await,
            Self::Check => handlers::push::check(app, input).await,
            Self::Forget => handlers::push::forget(app, input).await,
            Self::Host => handlers::push::host(app, caller).await,
            Self::Remove => handlers::push::remove(app, input, caller).await,
            Self::Test => handlers::push::test(app, input, caller).await,
        }
    }
}

impl DeviceRoute {
    const fn pattern(self) -> &'static str {
        match self {
            Self::MakeCode => "POST /api/pairing-codes",
            Self::Redeem => "POST /api/pairing-codes/redeem",
            Self::List => "GET /api/devices",
            Self::Revoke => "POST /api/devices/revoke",
            Self::MakeTicket => "POST /api/terminal-tickets",
        }
    }

    async fn serve(
        self,
        app: Arc<AppState>,
        input: Fields,
        credential: Credential,
    ) -> Result<Value, Error> {
        match self {
            Self::MakeCode => handlers::devices::make_code(&app, input, credential),
            Self::Redeem => handlers::devices::redeem(app, input).await,
            Self::List => handlers::devices::list(&app),
            Self::Revoke => handlers::devices::revoke(app, input).await,
            Self::MakeTicket => handlers::devices::make_ticket(&app, input, credential),
        }
    }
}

impl DeployRoute {
    /// The route for the `rest` of a path below `/api/deploys`, for a `POST`.
    fn parse(rest: &[&str]) -> Option<Self> {
        match rest {
            ["hub", "accept"] => Some(Self::AcceptHub),
            ["hub", "start"] => Some(Self::StartHub),
            ["hub", ..] => None,
            [entry, "note"] => Id::parse(entry).map(Self::SetNote),
            [entry, "go-on"] => Id::parse(entry).map(Self::GoOn),
            [entry, "call-off"] => Id::parse(entry).map(Self::CallOff),
            [entry, "resend"] => Id::parse(entry).map(Self::Resend),
            _ => None,
        }
    }

    const fn pattern(&self) -> &'static str {
        match self {
            Self::Request => "POST /api/deploy-requests",
            Self::SetNote(_) => "POST /api/deploys/<id>/note",
            Self::GoOn(_) => "POST /api/deploys/<id>/go-on",
            Self::CallOff(_) => "POST /api/deploys/<id>/call-off",
            Self::Resend(_) => "POST /api/deploys/<id>/resend",
            Self::AcceptHub => "POST /api/deploys/hub/accept",
            Self::StartHub => "POST /api/deploys/hub/start",
        }
    }

    async fn serve(
        self,
        app: Arc<AppState>,
        input: Fields,
        remote: Option<IpAddr>,
    ) -> Result<Value, Error> {
        match self {
            Self::Request => handlers::deploy::request(app, input, remote).await,
            Self::SetNote(entry) => handlers::deploy::set_note(app, entry, input).await,
            Self::GoOn(entry) => handlers::deploy::go_on(app, entry, remote).await,
            Self::CallOff(entry) => handlers::deploy::call_off(app, entry).await,
            Self::Resend(entry) => handlers::deploy::resend(app, entry).await,
            Self::AcceptHub => handlers::deploy::accept_hub(app, input).await,
            Self::StartHub => handlers::deploy::start_hub(app, remote).await,
        }
    }
}

impl LockedRoute {
    /// The route for the `rest` of a path below the deployments of the session `sid`.
    fn parse_deployments(method: &str, sid: Id, rest: &[&str]) -> Option<Self> {
        match (method, rest) {
            ("GET", []) => Some(Self::Deployments(sid)),
            ("POST", []) => Some(Self::AddDeployment(sid)),
            ("POST", ["hub"]) => Some(Self::DeclareDeployments(sid)),
            ("GET", [row]) if *row != "hub" => Some(Self::Deployment(sid, Id::parse(row)?)),
            ("POST", [row, "state"]) => Some(Self::SetDeploymentState(sid, Id::parse(row)?)),
            ("POST", [row, "run"]) => Some(Self::ReportDeploymentRun(sid, Id::parse(row)?)),
            ("POST", [row, "note"]) => Some(Self::SetDeploymentNote(sid, Id::parse(row)?)),
            ("POST", [row, "hold"]) => Some(Self::HoldDeployment(sid, Id::parse(row)?)),
            _ => None,
        }
    }

    const fn pattern(&self) -> &'static str {
        match self {
            Self::Session(_) => "GET /api/sessions/<sid>",
            Self::Item(..) => "GET /api/sessions/<sid>/items/<item>",
            Self::PatchItem(..) => "PATCH /api/sessions/<sid>/items/<item>",
            Self::SetUserInput(..) => "POST /api/sessions/<sid>/items/<item>/user",
            Self::MarkDoneByAgent(..) => "POST /api/sessions/<sid>/items/<item>/done",
            Self::SendMessage(_) => "POST /api/sessions/<sid>/messages",
            Self::SetArchived(_) => "POST /api/sessions/<sid>/archived",
            Self::DismissWindowNotice(_) => "POST /api/sessions/<sid>/window-notice",
            Self::Finish(_) => "POST /api/sessions/<sid>/finished",
            Self::GetDeployRequest => "GET /api/deploy-requests",
            Self::Deploys => "GET /api/deploys",
            Self::DeclareDeployments(_) => "POST /api/sessions/<sid>/deployments/hub",
            Self::Deployments(_) => "GET /api/sessions/<sid>/deployments",
            Self::PullDeployments(_) => "GET /api/sessions/<sid>/pull-deployments",
            Self::DeploymentWaits(_) => "POST /api/sessions/<sid>/deployment-waits",
            Self::AddDeployment(_) => "POST /api/sessions/<sid>/deployments",
            Self::Deployment(..) => "GET /api/sessions/<sid>/deployments/<row>",
            Self::SetDeploymentState(..) => "POST /api/sessions/<sid>/deployments/<row>/state",
            Self::ReportDeploymentRun(..) => "POST /api/sessions/<sid>/deployments/<row>/run",
            Self::SetDeploymentNote(..) => "POST /api/sessions/<sid>/deployments/<row>/note",
            Self::HoldDeployment(..) => "POST /api/sessions/<sid>/deployments/<row>/hold",
            Self::Shutdown => "POST /api/shutdown",
            Self::SetSilenced(_) => "POST /api/sessions/<sid>/silenced",
            Self::StartedSession(_) => "GET /api/start/<name>",
            Self::Waiting => "GET /api/waiting",
        }
    }

    const fn tab(&self) -> Option<&Id> {
        match self {
            Self::Session(sid)
            | Self::PatchItem(sid, _)
            | Self::MarkDoneByAgent(sid, _)
            | Self::SetArchived(sid)
            | Self::Finish(sid)
            | Self::DeclareDeployments(sid)
            | Self::Deployments(sid)
            | Self::PullDeployments(sid)
            | Self::DeploymentWaits(sid)
            | Self::AddDeployment(sid)
            | Self::Deployment(sid, _)
            | Self::SetDeploymentState(sid, _)
            | Self::ReportDeploymentRun(sid, _)
            | Self::SetDeploymentNote(sid, _)
            | Self::HoldDeployment(sid, _) => Some(sid),
            Self::Item(..)
            | Self::SetUserInput(..)
            | Self::SendMessage(_)
            | Self::DismissWindowNotice(_)
            | Self::SetSilenced(_)
            | Self::GetDeployRequest
            | Self::Deploys
            | Self::Shutdown
            | Self::StartedSession(_)
            | Self::Waiting => None,
        }
    }

    /// The session that may have something due for typed delivery once the request is served.
    const fn may_make_due(&self) -> Option<&Id> {
        match self {
            Self::SetUserInput(sid, _)
            | Self::MarkDoneByAgent(sid, _)
            | Self::SendMessage(sid)
            | Self::DeclareDeployments(sid) => Some(sid),
            _ => None,
        }
    }

    fn run(self, locked: &mut Locked<'_>, input: &Fields) -> Result<Value, Error> {
        match self {
            Self::Session(sid) => handlers::sessions::get(locked, &sid),
            Self::Item(sid, item) => handlers::items::get(locked, &sid, &item),
            Self::SetArchived(sid) => handlers::sessions::set_archived(locked, &sid, input),
            Self::DismissWindowNotice(sid) => {
                handlers::sessions::dismiss_window_notice(locked, &sid, input)
            }
            Self::Finish(sid) => handlers::sessions::finish(locked, &sid, input),
            Self::PatchItem(sid, item) => handlers::items::patch(locked, &sid, &item, input),
            Self::SetUserInput(sid, item) => {
                handlers::items::set_user_input(locked, &sid, &item, input)
            }
            Self::MarkDoneByAgent(sid, item) => {
                handlers::items::mark_done_by_agent(locked, &sid, &item, input)
            }
            Self::SendMessage(sid) => handlers::messages::send(locked, &sid, input),
            Self::GetDeployRequest => handlers::deploy::get(locked, input),
            Self::Deploys => handlers::deploy::list(locked),
            Self::DeclareDeployments(sid) => handlers::deployments::declare(locked, &sid, input),
            Self::Deployments(sid) => handlers::deployments::list(locked, &sid),
            Self::PullDeployments(_) => handlers::deploy::rows_of(locked, input),
            Self::DeploymentWaits(sid) => handlers::deployment_waits::set(locked, &sid, input),
            Self::AddDeployment(sid) => handlers::deployments::add(locked, &sid, input),
            Self::Deployment(sid, row) => handlers::deployments::show(locked, &sid, &row),
            Self::SetDeploymentState(sid, row) => {
                handlers::deployments::set_state(locked, &sid, &row, input)
            }
            Self::ReportDeploymentRun(sid, row) => {
                handlers::deployments::report_run(locked, &sid, &row, input)
            }
            Self::SetDeploymentNote(sid, row) => {
                handlers::deployments::set_note(locked, &sid, &row, input)
            }
            Self::HoldDeployment(sid, row) => {
                handlers::deployments::hold(locked, &sid, &row, input)
            }
            Self::Shutdown => Ok(handlers::shutdown::stop(locked)),
            Self::SetSilenced(sid) => handlers::sessions::set_silenced(locked, &sid, input),
            Self::StartedSession(name) => handlers::start::started_session(locked, &name),
            Self::Waiting => handlers::waiting::get(locked),
        }
    }
}

/// The session whose terminal `GET /api/sessions/<sid>/terminal` opens, for the method and the
/// raw path as [`Route::parse`] takes them. That path is no [`Route`]: its reply is a WebSocket,
/// not JSON. `None` for any other request, and for an invalid session id, which then gets the
/// 404 of an unknown path.
pub(crate) fn terminal_session(method: &Method, path: &str) -> Option<Id> {
    if method != Method::GET {
        return None;
    }
    match path
        .strip_prefix("/api/sessions/")?
        .split('/')
        .collect::<Vec<_>>()[..]
    {
        [sid, "terminal"] => Id::parse(sid),
        _ => None,
    }
}

/// The session host whose terminal `GET /api/start/<name>/terminal` opens, matched as
/// [`terminal_session`] matches its path. `None` for any other request, and for an invalid name.
pub(crate) fn starting_terminal(method: &Method, path: &str) -> Option<SessionName> {
    if method != Method::GET {
        return None;
    }
    match path
        .strip_prefix("/api/start/")?
        .split('/')
        .collect::<Vec<_>>()[..]
    {
        [name, "terminal"] => name.parse().ok(),
        _ => None,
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
    fn a_route_is_the_method_with_the_path() {
        assert_eq!(
            parse(&Method::PATCH, "/api/sessions/s/items/i"),
            Some(Route::Locked(LockedRoute::PatchItem(id("s"), id("i"))))
        );
        assert_eq!(
            parse(&Method::GET, "/api/sessions/s/items/i"),
            Some(Route::Locked(LockedRoute::Item(id("s"), id("i"))))
        );
        assert_eq!(parse(&Method::GET, "/api/board"), Some(Route::Board));
        assert_eq!(parse(&Method::POST, "/api/cleanup"), Some(Route::Cleanup));
        assert_eq!(
            parse(&Method::GET, "/api/addresses"),
            Some(Route::Addresses)
        );
        assert_eq!(parse(&Method::GET, "/api/usage"), Some(Route::Usage));
        assert_eq!(parse(&Method::GET, "/api/machine"), Some(Route::Machine));
        assert_eq!(
            parse(&Method::GET, "/api/waiting"),
            Some(Route::Locked(LockedRoute::Waiting))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s/registration"),
            Some(Route::Register(id("s")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/ending"),
            Some(Route::EndSession(id("s.1")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/events"),
            Some(Route::TakeEvent(id("s.1")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/pause"),
            Some(Route::Pause(id("s.1")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/resume"),
            Some(Route::Resume(id("s.1")))
        );
        assert_eq!(parse(&Method::POST, "/api/pauses"), Some(Route::PauseAll));
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/silenced"),
            Some(Route::Locked(LockedRoute::SetSilenced(id("s.1"))))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/messages"),
            Some(Route::Locked(LockedRoute::SendMessage(id("s.1"))))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/tag"),
            Some(Route::SetTag(id("s.1")))
        );
        assert_eq!(
            parse(&Method::GET, "/api/session-controls"),
            Some(Route::SessionControls)
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/resumed-start"),
            Some(Route::ResumedStart(id("s.1")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/window"),
            Some(Route::OpenWindow(id("s.1")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/window-notice"),
            Some(Route::Locked(LockedRoute::DismissWindowNotice(id("s.1"))))
        );
        assert_eq!(
            parse(&Method::GET, "/api/sessions/s.1/initiative"),
            Some(Route::Initiative(id("s.1")))
        );
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/initiative"),
            Some(Route::NameInitiative(id("s.1")))
        );
        assert_eq!(parse(&Method::POST, "/api/start"), Some(Route::Start));
        assert_eq!(
            parse(&Method::POST, "/api/start/app.1/ending"),
            Some(Route::EndStarting("app.1".parse().unwrap()))
        );
        assert_eq!(parse(&Method::GET, "/api/start"), Some(Route::StartSignal));
        assert_eq!(
            parse(&Method::GET, "/api/directories"),
            Some(Route::Directories)
        );
        assert_eq!(
            parse(&Method::GET, "/api/start/app.1"),
            Some(Route::Locked(LockedRoute::StartedSession(
                "app.1".to_owned()
            )))
        );
    }

    #[test]
    fn the_ids_of_a_phase_and_a_task_are_decoded_once() {
        let path = "/api/sessions/s/initiative/phases/a%20b%2Fc/tasks/50%2525/timeline";
        let task = TaskId::new("a b/c", "50%25");
        assert_eq!(
            parse(&Method::GET, path),
            Some(Route::TaskTimeline { sid: id("s"), task })
        );
        assert_eq!(
            parse(
                &Method::GET,
                "/api/sessions/s/initiative/phases/%c5%BC+/agents"
            ),
            Some(Route::PhaseAgents {
                sid: id("s"),
                phase: "ż+".to_owned()
            })
        );
        for segment in ["%", "%2", "%zz", "%+1", "%ff", "%C5"] {
            for path in [
                format!("phases/{segment}/agents"),
                format!("phases/{segment}/changes"),
                format!("phases/1/tasks/{segment}/changes/file"),
            ] {
                let path = format!("/api/sessions/s/initiative/{path}");
                assert_eq!(parse(&Method::GET, &path), None, "{path}");
            }
        }
    }

    #[test]
    fn push_notifications_have_a_route_for_each_operation() {
        for (method, other, path, route) in [
            (Method::GET, Method::POST, "/api/push", PushRoute::State),
            (
                Method::POST,
                Method::GET,
                "/api/push/subscriptions",
                PushRoute::Subscribe,
            ),
            (
                Method::POST,
                Method::GET,
                "/api/push/subscriptions/check",
                PushRoute::Check,
            ),
            (
                Method::POST,
                Method::GET,
                "/api/push/subscriptions/forget",
                PushRoute::Forget,
            ),
            (Method::GET, Method::POST, "/api/push/host", PushRoute::Host),
            (
                Method::POST,
                Method::GET,
                "/api/push/subscriptions/remove",
                PushRoute::Remove,
            ),
            (Method::POST, Method::GET, "/api/push/test", PushRoute::Test),
        ] {
            assert_eq!(parse(&method, path), Some(Route::Push(route)), "{path}");
            assert_eq!(parse(&other, path), None, "{other} {path}");
            assert_eq!(parse(&method, &format!("{path}/")), None, "{path}/");
        }
    }

    #[test]
    fn the_paired_devices_have_a_route_for_each_operation() {
        let (get, post) = (Method::GET, Method::POST);
        for (method, other, path, route) in [
            (&post, &get, "/api/pairing-codes", DeviceRoute::MakeCode),
            (
                &post,
                &get,
                "/api/pairing-codes/redeem",
                DeviceRoute::Redeem,
            ),
            (&get, &post, "/api/devices", DeviceRoute::List),
            (&post, &get, "/api/devices/revoke", DeviceRoute::Revoke),
            (
                &post,
                &get,
                "/api/terminal-tickets",
                DeviceRoute::MakeTicket,
            ),
        ] {
            assert_eq!(parse(method, path), Some(Route::Devices(route)), "{path}");
            assert_eq!(parse(other, path), None, "{other} {path}");
            assert_eq!(parse(method, &format!("{path}/")), None, "{path}/");
        }
    }

    #[test]
    fn the_terminal_of_a_session_is_a_get_and_no_route() {
        assert_eq!(
            terminal_session(&Method::GET, "/api/sessions/s.1/terminal"),
            Some(id("s.1"))
        );
        assert_eq!(parse(&Method::GET, "/api/sessions/s.1/terminal"), None);
        for (method, path) in [
            (Method::POST, "/api/sessions/s/terminal"),
            (Method::PATCH, "/api/sessions/s/terminal"),
            (Method::GET, "/api/sessions/s%20x/terminal"),
            (Method::GET, "/api/sessions//terminal"),
            (Method::GET, "/api/sessions/s/terminal/"),
            (Method::GET, "/api/sessions/s/terminal/x"),
            (Method::GET, "/api/sessions/s"),
            (Method::GET, "/api/sessions/terminal"),
            (Method::GET, "/api/session/s/terminal"),
            (Method::GET, "/API/sessions/s/terminal"),
        ] {
            assert_eq!(terminal_session(&method, path), None, "{method} {path}");
        }
    }

    #[test]
    fn the_terminal_of_a_starting_session_is_a_get_with_a_valid_name_and_no_route() {
        assert_eq!(
            starting_terminal(&Method::GET, "/api/start/app.1/terminal"),
            Some("app.1".parse().unwrap())
        );
        assert_eq!(parse(&Method::GET, "/api/start/app.1/terminal"), None);
        let too_long = format!("/api/start/{}/terminal", "a".repeat(65));
        for (method, path) in [
            (Method::POST, "/api/start/app/terminal"),
            (Method::PATCH, "/api/start/app/terminal"),
            (Method::GET, "/api/start/two%20words/terminal"),
            (Method::GET, "/api/start/../terminal"),
            (Method::GET, "/api/start//terminal"),
            (Method::GET, too_long.as_str()),
            (Method::GET, "/api/start/app/terminal/"),
            (Method::GET, "/api/start/app/terminal/x"),
            (Method::GET, "/api/start/app/extra"),
            (Method::GET, "/api/start/app"),
            (Method::GET, "/api/start/terminal"),
            (Method::GET, "/api/sessions/app/terminal"),
        ] {
            assert_eq!(starting_terminal(&method, path), None, "{method} {path}");
        }
    }

    #[test]
    fn an_image_is_taken_by_a_post_for_a_valid_session_id_only() {
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s.1/images"),
            Some(Route::TakeImage(id("s.1")))
        );
        for method in [Method::GET, Method::PATCH, Method::PUT, Method::DELETE] {
            assert_eq!(parse(&method, "/api/sessions/s/images"), None, "{method}");
        }
        for path in [
            "/api/sessions/s/images/",
            "/api/sessions/s/images/x",
            "/api/sessions//images",
            "/api/sessions/images",
            "/api/sessions/s%2Fx/images",
            "/api/sessions/s%2fx/images",
            "/api/sessions/s/x/images",
            "/api/sessions/../images",
            "/api/sessions/%2E%2E/images",
            "/api/sessions/s/../images",
            "/api/start/app/images",
        ] {
            assert_eq!(parse(&Method::POST, path), None, "{path}");
        }
    }

    #[test]
    fn the_deployments_of_a_session_have_a_route_for_each_operation() {
        let row = || (id("s.1"), id("deploy-shop.api-42"));
        for (path, route) in [
            ("hub", LockedRoute::DeclareDeployments(id("s.1"))),
            (
                "deploy-shop.api-42/state",
                LockedRoute::SetDeploymentState(row().0, row().1),
            ),
            (
                "deploy-shop.api-42/run",
                LockedRoute::ReportDeploymentRun(row().0, row().1),
            ),
            (
                "deploy-shop.api-42/note",
                LockedRoute::SetDeploymentNote(row().0, row().1),
            ),
            (
                "deploy-shop.api-42/hold",
                LockedRoute::HoldDeployment(row().0, row().1),
            ),
        ] {
            let path = format!("/api/sessions/s.1/deployments/{path}");
            assert_eq!(parse(&Method::POST, &path), Some(Route::Locked(route)));
            assert_eq!(parse(&Method::GET, &path), None, "{path}");
        }
        let path = "/api/sessions/s.1/deployments";
        assert_eq!(
            parse(&Method::GET, path),
            Some(Route::Locked(LockedRoute::Deployments(id("s.1"))))
        );
        assert_eq!(
            parse(&Method::POST, path),
            Some(Route::Locked(LockedRoute::AddDeployment(id("s.1"))))
        );
        assert_eq!(
            parse(&Method::GET, &format!("{path}/deploy-shop.api-42")),
            Some(Route::Locked(LockedRoute::Deployment(row().0, row().1)))
        );
        for path in [
            "/api/sessions/s/deployments/",
            "/api/sessions/s/deployments/d",
            "/api/sessions/s/deployments/d/title",
            "/api/sessions/s/deployments/a%20b/state",
            "/api/sessions/s%20x/deployments",
        ] {
            assert_eq!(parse(&Method::POST, path), None, "{path}");
        }
    }

    #[test]
    fn the_deploy_queue_has_a_route_for_each_write_of_the_user() {
        let entry = || id("deploy-example-org-shop.api-42");
        for (path, route) in [
            ("deploy-requests", DeployRoute::Request),
            (
                "deploys/deploy-example-org-shop.api-42/note",
                DeployRoute::SetNote(entry()),
            ),
            (
                "deploys/deploy-example-org-shop.api-42/go-on",
                DeployRoute::GoOn(entry()),
            ),
            (
                "deploys/deploy-example-org-shop.api-42/call-off",
                DeployRoute::CallOff(entry()),
            ),
            (
                "deploys/deploy-example-org-shop.api-42/resend",
                DeployRoute::Resend(entry()),
            ),
            ("deploys/hub/accept", DeployRoute::AcceptHub),
            ("deploys/hub/start", DeployRoute::StartHub),
        ] {
            let path = format!("/api/{path}");
            assert_eq!(parse(&Method::POST, &path), Some(Route::Deploy(route)));
        }
        assert_eq!(
            parse(&Method::GET, "/api/deploys"),
            Some(Route::Locked(LockedRoute::Deploys))
        );
        for path in [
            "/api/deploys",
            "/api/deploys/",
            "/api/deploys/d",
            "/api/deploys/d/title",
            "/api/deploys/hub/note",
            "/api/deploys/a%20b/note",
            "/api/deploys/d/note/",
        ] {
            assert_eq!(parse(&Method::POST, path), None, "{path}");
        }
        for path in [
            "/api/deploys/d/note",
            "/api/deploys/hub/accept",
            "/api/deploys/hub/start",
        ] {
            assert_eq!(parse(&Method::GET, path), None, "{path}");
        }
    }

    #[test]
    fn a_known_path_with_another_method_is_no_route() {
        assert_eq!(parse(&Method::POST, "/api/board"), None);
        assert_eq!(parse(&Method::GET, "/api/cleanup"), None);
        assert_eq!(parse(&Method::PATCH, "/api/cleanup"), None);
        assert_eq!(parse(&Method::POST, "/api/addresses"), None);
        assert_eq!(parse(&Method::POST, "/api/usage"), None);
        assert_eq!(parse(&Method::POST, "/api/machine"), None);
        assert_eq!(parse(&Method::POST, "/api/waiting"), None);
        assert_eq!(parse(&Method::GET, "/api/shutdown"), None);
        assert_eq!(parse(&Method::GET, "/api/sessions/s/registration"), None);
        for method in [Method::GET, Method::PATCH, Method::PUT, Method::DELETE] {
            assert_eq!(parse(&method, "/api/sessions/s/ending"), None, "{method}");
        }
        for method in [Method::PATCH, Method::PUT, Method::DELETE] {
            let path = "/api/sessions/s/initiative";
            assert_eq!(parse(&method, path), None, "{method}");
        }
        for path in [
            "/api/pauses",
            "/api/sessions/s/events",
            "/api/sessions/s/messages",
            "/api/sessions/s/pause",
            "/api/sessions/s/resume",
            "/api/sessions/s/silenced",
            "/api/sessions/s/tag",
        ] {
            assert_eq!(parse(&Method::GET, path), None, "{path}");
        }
        assert_eq!(parse(&Method::POST, "/api/session-controls"), None);
        assert_eq!(parse(&Method::GET, "/api/sessions/s.1/resumed-start"), None);
        assert_eq!(parse(&Method::GET, "/api/sessions/s.1/window"), None);
        assert_eq!(parse(&Method::POST, "/api/sessions/s%20x/events"), None);
        assert_eq!(parse(&Method::POST, "/api/sessions/s%20x/ending"), None);
        assert_eq!(parse(&Method::POST, "/api/sessions/s/ending/"), None);
        assert_eq!(parse(&Method::POST, "/api/start/"), None);
        assert_eq!(parse(&Method::POST, "/api/start/app"), None);
        for method in [Method::GET, Method::PATCH, Method::PUT, Method::DELETE] {
            assert_eq!(parse(&method, "/api/start/app/ending"), None, "{method}");
        }
        let too_long = format!("/api/start/{}/ending", "a".repeat(65));
        for path in [
            "/api/start/two%20words/ending",
            "/api/start/../ending",
            "/api/start//ending",
            too_long.as_str(),
            "/api/start/app/ending/",
        ] {
            assert_eq!(parse(&Method::POST, path), None, "{path}");
        }
        assert_eq!(parse(&Method::PATCH, "/api/start"), None);
        assert_eq!(parse(&Method::POST, "/api/directories"), None);
        assert_eq!(parse(&Method::GET, "/api/start/app/extra"), None);
        assert_eq!(
            parse(&Method::POST, "/api/sessions/s%20x/registration"),
            None
        );
    }

    #[test]
    fn paths_are_not_normalised() {
        for path in [
            "/api/board/",
            "/api//board",
            "/api/sessions/s%20x",
            "/api/sessions/",
            "/api/sessions/s/items/i/",
            "/api/sessions/s/initiative/",
            "/api/sessions/s%2Fx/initiative",
            "/api/sessions/s/x/initiative",
            "/api/sessions/../initiative",
            "/api/sessions/%2e%2e/initiative",
            "/api/sessions//initiative",
            "/API/board",
        ] {
            assert_eq!(parse(&Method::GET, path), None, "{path}");
            assert_eq!(parse(&Method::POST, path), None, "{path}");
        }
    }
}
