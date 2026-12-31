//! What a request can fail with, and how each failure is answered.

use std::io;

use axum::http::StatusCode;
use board_core::board::{MalformedItem, NoSuchItem};
use board_core::deploy_queue::QueueRefusal;
use board_core::deployments::UnknownState;
use board_core::store::{LoadError, StoreError};
use board_core::typed_delivery::{CloseError, SendAgainError};
use tokio::task::JoinError;

use crate::cleanup::UnreadableDirectory;
use crate::deploy_lines::DeployLinesError;
use crate::deploy_queue::DeployQueueError;
use crate::paired_devices::PairingError;
use crate::push::key::PushKeyError;
use crate::push::subscriptions::SubscriptionStoreError;
use crate::start::StartFailure;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    /// A request the board turns down, with the reply it is given.
    #[error("{message}")]
    Rejected { status: StatusCode, message: String },
    /// A request that the state of its session does not allow, with the word by which a page tells
    /// the reasons apart.
    #[error("{message}")]
    Refused {
        kind: &'static str,
        message: &'static str,
    },
    /// A request by name for a starting session that has registered since, as the session `sid`.
    #[error("this session has registered")]
    Registered { sid: String },
    #[error(transparent)]
    Load(#[from] LoadError),
    #[error(transparent)]
    NoSuchItem(#[from] NoSuchItem),
    #[error(transparent)]
    Malformed(#[from] MalformedItem),
    #[error(transparent)]
    Queue(#[from] QueueRefusal),
    #[error(transparent)]
    DeployQueue(#[from] DeployQueueError),
    #[error(transparent)]
    DeployLines(#[from] DeployLinesError),
    #[error(transparent)]
    UnknownState(#[from] UnknownState),
    #[error(transparent)]
    Close(#[from] CloseError),
    #[error(transparent)]
    SendAgain(#[from] SendAgainError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    UnreadableDirectory(#[from] UnreadableDirectory),
    #[error(transparent)]
    Serialize(#[from] serde_json::Error),
    #[error("the file {0} that the server serves is missing")]
    MissingAsset(&'static str),
    #[error("the task serving the request did not finish")]
    Task(#[from] JoinError),
    #[error(transparent)]
    Start(#[from] StartFailure),
    #[error("cannot make an id for the start")]
    StartId(#[source] getrandom::Error),
    #[error("cannot make an id for the message")]
    MessageId(#[source] getrandom::Error),
    #[error("the control sockets of the session hosts cannot be read")]
    ControlSockets(#[source] io::Error),
    #[error("the images directory cannot be used")]
    ImagesDirectory(#[source] io::Error),
    #[error(transparent)]
    PushSubscriptions(#[from] SubscriptionStoreError),
    #[error(transparent)]
    PushKey(#[from] PushKeyError),
    #[error(transparent)]
    Pairing(#[from] PairingError),
}

impl Error {
    pub fn rejected(status: StatusCode, message: impl Into<String>) -> Self {
        Self::Rejected {
            status,
            message: message.into(),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::rejected(StatusCode::BAD_REQUEST, message)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::rejected(StatusCode::UNAUTHORIZED, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::rejected(StatusCode::NOT_FOUND, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::rejected(StatusCode::FORBIDDEN, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::rejected(StatusCode::CONFLICT, message)
    }

    /// The status and message the failure is answered with, or `None` for one that is the
    /// server's own and is answered with a generic failure after it is logged.
    pub fn reply(&self) -> Option<(StatusCode, String)> {
        match self {
            Self::Rejected { status, message } => Some((*status, message.clone())),
            Self::Load(LoadError::NoBoard { .. })
            | Self::NoSuchItem(_)
            | Self::Close(CloseError::NoSuchItem(_))
            | Self::SendAgain(SendAgainError::NoSuchItem(_)) => {
                Some((StatusCode::NOT_FOUND, self.to_string()))
            }
            Self::Refused { .. }
            | Self::Registered { .. }
            | Self::Close(CloseError::NotClosable(_))
            | Self::DeployQueue(
                DeployQueueError::NoPrivateDirectory | DeployQueueError::Unusable,
            )
            | Self::SendAgain(SendAgainError::NothingToSendAgain(_))
            | Self::PushSubscriptions(SubscriptionStoreError::Full) => {
                Some((StatusCode::CONFLICT, self.to_string()))
            }
            Self::UnknownState(_) => Some((StatusCode::BAD_REQUEST, self.to_string())),
            Self::Start(_) => Some((StatusCode::SERVICE_UNAVAILABLE, self.to_string())),
            Self::Load(LoadError::Unreadable(_)) => {
                Some((StatusCode::INTERNAL_SERVER_ERROR, self.to_string()))
            }
            Self::Pairing(error) => error.status().map(|status| (status, self.to_string())),
            Self::Queue(refusal) => Some((
                StatusCode::from_u16(refusal.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                refusal.to_string(),
            )),
            Self::DeployQueue(DeployQueueError::Directory(_) | DeployQueueError::Serialize(_))
            | Self::DeployLines(_)
            | Self::SendAgain(SendAgainError::Malformed(_))
            | Self::Malformed(_)
            | Self::Store(_)
            | Self::UnreadableDirectory(_)
            | Self::Serialize(_)
            | Self::MissingAsset(_)
            | Self::Task(_)
            | Self::StartId(_)
            | Self::MessageId(_)
            | Self::ControlSockets(_)
            | Self::ImagesDirectory(_)
            | Self::PushSubscriptions(_)
            | Self::PushKey(_) => None,
        }
    }

    /// What a program printed that explains the failure, answered next to its message.
    pub fn output(&self) -> Option<&str> {
        match self {
            Self::Start(failure) => failure.output(),
            _ => None,
        }
    }

    /// The session to ask for instead, answered next to the message.
    pub fn sid(&self) -> Option<&str> {
        match self {
            Self::Registered { sid } => Some(sid),
            _ => None,
        }
    }

    /// The word for the reason of a refusal, answered next to the message.
    pub const fn kind(&self) -> Option<&'static str> {
        match self {
            Self::Refused { kind, .. } => Some(*kind),
            _ => None,
        }
    }
}

/// An error and each of its causes, one to a line.
pub(crate) fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push_str("\ncaused by: ");
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use board_core::deploy::Refusal;

    use super::*;

    #[test]
    fn a_refused_deploy_request_keeps_its_status_and_message() {
        let refusal = Refusal::NoHub {
            missing: "a setting is not set".to_owned(),
        };
        let message = refusal.to_string();
        assert_eq!(
            Error::from(QueueRefusal::from(refusal)).reply(),
            Some((StatusCode::SERVICE_UNAVAILABLE, message))
        );
    }

    #[test]
    fn a_missing_board_is_a_404_and_a_failed_task_is_the_server_own() {
        let missing = Error::from(LoadError::NoBoard { sid: "s".into() });
        assert_eq!(
            missing.reply().map(|(status, _)| status),
            Some(StatusCode::NOT_FOUND)
        );
        assert!(Error::MissingAsset("index.html").reply().is_none());
    }
}
