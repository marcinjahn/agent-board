use crate::deploy;
use crate::deployments::DeploymentError;

/// How long a deploy note may be.
pub const MAX_NOTE_CHARS: usize = 500;

/// What is said of an entry whose note the accepted hub does not read.
pub const NOTE_UNREAD: &str = "This hub does not read notes. Deploy without the note, or start a \
    hub whose skill reads them.";

/// What is said of a hub that was launched without a session key.
pub const KEYLESS: &str = "This hub has no key of its own; start a fresh one";

/// A change of the queue that is turned down, in the sentence its caller is answered with.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueueRefusal {
    #[error(transparent)]
    Address(#[from] deploy::Refusal),
    #[error(transparent)]
    Deployment(#[from] DeploymentError),
    #[error("a deploy note has at most {MAX_NOTE_CHARS} characters")]
    NoteTooLong,
    #[error("{NOTE_UNREAD}")]
    NoteUnread,
    #[error("deployment {0} is finished")]
    Finished(String),
    #[error("deployment {0} is not held")]
    NotHeld(String),
    #[error("say in short words what the deployment is held before")]
    NoHoldWords,
    #[error("the deploy hub is working on deployment {0}, so it cannot be called off now")]
    UnderWay(String),
    #[error("deployment {0} was called off; end it as cancelled")]
    CalledOff(String),
    #[error("deployment {0} has no unconfirmed message to send again")]
    NothingToSendAgain(String),
    #[error(
        "only the accepted deploy hub can do this; a session that said it is the hub waits until \
         the owner presses \"Accept\" on the Deploys place of the board"
    )]
    NotTheHub,
    #[error("session {0} does not say that it is a deploy hub")]
    NotDeclared(String),
}

impl QueueRefusal {
    /// The HTTP status it is answered with.
    #[must_use]
    pub const fn status(&self) -> u16 {
        match self {
            Self::Address(refusal) => refusal.status(),
            Self::Deployment(DeploymentError::NoSuchRow(_)) => 404,
            Self::Deployment(DeploymentError::NotDeployable | DeploymentError::NotARun)
            | Self::NoteTooLong
            | Self::NoHoldWords => 400,
            Self::NotTheHub => 403,
            Self::Deployment(DeploymentError::IdTaken(_))
            | Self::NoteUnread
            | Self::Finished(_)
            | Self::NotHeld(_)
            | Self::UnderWay(_)
            | Self::CalledOff(_)
            | Self::NothingToSendAgain(_)
            | Self::NotDeclared(_) => 409,
        }
    }
}
