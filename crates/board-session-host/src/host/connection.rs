//! Connections on the control socket: the handshake, and serving each role on behalf of the
//! session's event loop.

use std::time::Duration;

use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::Size;
use crate::protocol::{self, Hello, Message, Role, SizeChange};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const RESIZE_TIMEOUT: Duration = Duration::from_secs(5);
/// Messages queued for a desktop viewer; a full queue holds up the session's output.
const VIEWER_QUEUE: usize = 64;
/// How long accepting pauses after a failure, such as running out of descriptors.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// Identifies a desktop viewer for as long as it is attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ViewerId(pub(super) u64);

/// What a connection asks of the session's event loop.
#[derive(Debug)]
pub(super) enum Request {
    Join(Joining),
    ViewerSize {
        viewer: ViewerId,
        size: Size,
    },
    ViewerLeft {
        viewer: ViewerId,
    },
    Resize {
        change: SizeChange,
        reply: oneshot::Sender<Size>,
    },
}

/// A desktop viewer asking to join.
#[derive(Debug)]
pub(super) struct Joining {
    /// The viewer's outgoing queue, drained by `writer`.
    pub(super) outgoing: mpsc::Sender<Message>,
    pub(super) writer: JoinHandle<()>,
    /// The viewer's identity when it joined, `None` when it was refused.
    pub(super) reply: oneshot::Sender<Option<ViewerId>>,
}

/// Where connections deliver what they receive.
#[derive(Debug, Clone)]
pub(super) struct Endpoints {
    pub(super) requests: mpsc::Sender<Request>,
    /// Input for the program.
    pub(super) input: mpsc::UnboundedSender<Vec<u8>>,
}

/// Accepts connections for as long as it runs, serving each one that comes from this user.
pub(super) async fn accept_connections(listener: UnixListener, endpoints: Endpoints) {
    let uid = rustix::process::getuid().as_raw();
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                if stream
                    .peer_cred()
                    .is_ok_and(|credentials| credentials.uid() == uid)
                {
                    tokio::spawn(serve(stream, endpoints.clone()));
                }
            }
            Err(_) => tokio::time::sleep(ACCEPT_BACKOFF).await,
        }
    }
}

async fn serve(mut stream: UnixStream, endpoints: Endpoints) {
    let ours = Hello::new(Role::SessionHost);
    let handshake = timeout(HANDSHAKE_TIMEOUT, protocol::accept(&mut stream, &ours));
    let Ok(Ok(opened)) = handshake.await else {
        return;
    };
    match opened.peer.role {
        Role::DesktopViewer => serve_viewer(stream, endpoints).await,
        Role::Resize => serve_resize(stream, &endpoints.requests).await,
        _ => {}
    }
}

async fn serve_resize(mut stream: UnixStream, requests: &mpsc::Sender<Request>) {
    let Ok(Ok(Some(Message::Resize(change)))) =
        timeout(RESIZE_TIMEOUT, protocol::read_message(&mut stream)).await
    else {
        return;
    };
    let (reply, size) = oneshot::channel();
    if requests
        .send(Request::Resize { change, reply })
        .await
        .is_err()
    {
        return;
    }
    if let Ok(size) = size.await {
        let _ = protocol::write_message(&mut stream, &Message::Size(size)).await;
    }
}

async fn serve_viewer(stream: UnixStream, endpoints: Endpoints) {
    let (mut reader, mut writer) = stream.into_split();
    let (outgoing, mut queue) = mpsc::channel(VIEWER_QUEUE);
    let writer = tokio::spawn(async move {
        while let Some(message) = queue.recv().await {
            if protocol::write_message(&mut writer, &message)
                .await
                .is_err()
            {
                break;
            }
        }
    });
    let (reply, joined) = oneshot::channel();
    let joining = Joining {
        outgoing,
        writer,
        reply,
    };
    if endpoints
        .requests
        .send(Request::Join(joining))
        .await
        .is_err()
    {
        return;
    }
    let Ok(Some(viewer)) = joined.await else {
        return;
    };

    loop {
        match protocol::read_message(&mut reader).await {
            Ok(Some(Message::Input(bytes))) => {
                let _ = endpoints.input.send(bytes);
            }
            Ok(Some(Message::Size(size))) => {
                let request = Request::ViewerSize { viewer, size };
                if endpoints.requests.send(request).await.is_err() {
                    return;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    let _ = endpoints
        .requests
        .send(Request::ViewerLeft { viewer })
        .await;
}
