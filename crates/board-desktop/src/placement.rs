//! Placement: opening a terminal command in a window on a new last workspace of the session
//! output, leaving the desktop as it was.

use std::time::Duration;

use crate::user_manager::UserEnvironment;

pub mod plain;
pub mod umbriel;

/// Tells a placement whether what it opened is up, and by which processes to know its window.
pub trait SessionWatch {
    /// The process ancestry by which the window is known, `None` while what runs in it is not up
    /// yet. Its first pid is that of the process the caller waits for: the session host of a
    /// session that starts, or the viewer that attaches to one that runs. Several viewers may
    /// attach at a time, so theirs may follow each other and grow while the window is looked for.
    ///
    /// # Errors
    ///
    /// Returns [`Stopped`] when the [`SessionWatch`] found its own reason to stop waiting.
    fn window_ancestry(&mut self) -> Result<Option<Vec<u32>>, Stopped>;
}

/// A [`SessionWatch`] that found its own reason to stop, and keeps that reason for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

/// What to open.
#[derive(Debug, Clone, Copy)]
pub struct Opening<'a> {
    /// The command line, for a shell, that opens the session in a terminal window.
    pub command: &'a str,
    /// The output to open the window on, by its connector name or its identity. `None`, or a
    /// name that matches no output that is connected, enabled and powered, means the output that
    /// has focus.
    pub session_output: Option<&'a str>,
    /// The environment of the user manager, which the desktop's programs run with.
    pub environment: &'a UserEnvironment,
}

/// Where the session's window ended up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placed {
    /// On the new last workspace of the output.
    OnNewWorkspace { output: String, workspace: String },
    /// On another workspace than the new one; the window was left there.
    Elsewhere { output: String, workspace: String },
    /// The window manager does not place windows, so the session is up but nothing is known
    /// about its window.
    Unplaced,
    /// A waiting window: every monitor is powered off, so the window has no workspace of its own
    /// until a monitor comes on.
    Waiting,
}

/// What kind of start a start made now would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartKind {
    /// The window opens on a new last workspace of an output.
    Ordinary,
    /// A screens-off start: there is an enabled output and none of the enabled outputs is
    /// powered, so the session's window will be a waiting window.
    ScreensOff,
}

/// What a placement opened: where the window ended up, and whether it went to the output that
/// has focus because the session output could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub placed: Placed,
    /// `Some` only when a session output was given and no enabled, powered output matched it.
    pub fallback: Option<OutputFallback>,
}

impl From<Placed> for Opened {
    fn from(placed: Placed) -> Self {
        Self {
            placed,
            fallback: None,
        }
    }
}

/// The session output that could not be used, why, and the output used instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputFallback {
    /// The session output as it was given.
    pub configured: String,
    /// Why the session output was not used.
    pub reason: FallbackReason,
    /// The connector name of the output used.
    pub used: String,
    /// The identity of the output used, when it reports one.
    pub used_identity: Option<String>,
}

/// Why the session output was not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    /// It names no enabled output.
    NotConnected,
    /// It names an enabled output that is powered off.
    PoweredOff,
}

/// What went wrong with a request to the window manager. The messages are the details only,
/// for logs; whoever reports the failure puts them in a sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WindowManagerFailure {
    /// The window manager's client could not be run, did not finish in time, or printed nothing
    /// readable; the client's own message.
    #[error("{0}")]
    NotAnswering(String),
    /// The window manager cannot be reached: its client's own words, or the reason found before
    /// any request was sent.
    #[error("{0}")]
    Unreachable(String),
    /// The window manager answered the request with an error.
    #[error("`{request}`: {words}")]
    Refused {
        /// The command line as the window manager's client describes it.
        request: String,
        /// The window manager's own message, or the client's exit status when it gave none.
        words: String,
    },
}

/// Why the terminal could not be started.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpawnFailure {
    /// The request to the window manager to start the terminal failed.
    #[error("{0}")]
    WindowManager(WindowManagerFailure),
    /// The program that starts the terminal failed.
    #[error("{0}")]
    Program(String),
}

/// Why a window could not be opened. The messages are the details only; whoever reports the
/// failure puts them in a sentence.
#[derive(Debug, thiserror::Error)]
pub enum PlacementError {
    #[error("{0}")]
    WindowManager(WindowManagerFailure),
    #[error("no output has focus")]
    NoOutput,
    #[error("output {output} has no empty workspace at its end")]
    NoEmptyWorkspace { output: String },
    #[error("the focus did not move to the new workspace on {output}")]
    NoFocus { output: String },
    #[error("{0}")]
    Spawn(SpawnFailure),
    #[error("the session's window did not appear")]
    WindowTimeout,
    /// What was to run in the window, which the watch waited for, did not come up.
    #[error("the session host did not come up")]
    SessionTimeout,
    #[error("the session's watch stopped the wait")]
    Stopped,
}

/// Opens a terminal command in a window and waits until its watch finds what runs in it.
pub trait Placement: Send + Sync {
    /// Opens `opening.command` in a window on a new last workspace of the target output, and
    /// returns with the desktop as it was.
    ///
    /// # Errors
    ///
    /// Returns a [`PlacementError`] saying why the window could not be opened or what runs in it
    /// did not come up.
    fn open(
        &self,
        opening: &Opening<'_>,
        watch: &mut dyn SessionWatch,
    ) -> Result<Opened, PlacementError>;

    /// What kind of start a start made now, with the user manager's `environment`, would be.
    /// Nothing on the desktop is changed.
    ///
    /// # Errors
    ///
    /// Returns a [`WindowManagerFailure`] when the window manager could not be asked.
    fn start_kind(&self, environment: &UserEnvironment) -> Result<StartKind, WindowManagerFailure>;
}

/// The waits of a placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timings {
    /// How long one request to the window manager or the user manager may take.
    pub request: Duration,
    /// How long the focus may take to move to the new workspace.
    pub focus: Duration,
    /// How long the window and what the watch waits for may take to appear after the terminal
    /// command was started.
    pub appear: Duration,
    /// How often the windows and the session watch are looked at.
    pub poll: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            request: Duration::from_secs(5),
            focus: Duration::from_secs(1),
            appear: Duration::from_secs(15),
            poll: Duration::from_millis(50),
        }
    }
}
