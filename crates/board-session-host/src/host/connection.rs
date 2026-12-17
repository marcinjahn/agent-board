//! Connections on the control socket: the handshake, and serving each role on behalf of the
//! session's event loop.

use std::time::Duration;

use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::viewer_queue::ViewerQueue;
use super::viewers::ViewerId;
use crate::Size;
use crate::protocol::{self, Hello, Message, Role};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const REFUSAL_TIMEOUT: Duration = Duration::from_secs(5);
/// How long accepting pauses after a failure, such as running out of descriptors.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// What a connection asks of the session's event loop.
#[derive(Debug)]
pub(super) enum Request {
    Open(Opening),
    /// A server connection becomes a browser viewer.
    Join {
        id: ViewerId,
    },
    ViewerSize {
        id: ViewerId,
        size: Size,
    },
    Closed {
        id: ViewerId,
    },
}

/// The roles the session serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Served {
    /// Joins as a desktop viewer at once.
    DesktopViewer,
    /// Stays connected, and becomes a browser viewer when it sends `Join`.
    Server,
}

/// A connection that completed its handshake in a role the session serves.
#[derive(Debug)]
pub(super) struct Opening {
    pub(super) role: Served,
    /// The connection's outgoing queue, drained by `writer`.
    pub(super) queue: ViewerQueue,
    pub(super) writer: JoinHandle<()>,
    /// The connection's id.
    pub(super) reply: oneshot::Sender<ViewerId>,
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
        Role::DesktopViewer => serve_role(stream, endpoints, Served::DesktopViewer).await,
        Role::Server => serve_role(stream, endpoints, Served::Server).await,
        _ => refuse_role(&mut stream).await,
    }
}

async fn refuse_role(stream: &mut UnixStream) {
    let refused = Message::Refused {
        reason: "unknown role".to_owned(),
    };
    let _ = timeout(REFUSAL_TIMEOUT, protocol::write_message(stream, &refused)).await;
}

/// Hands the connection to the session, which writes to it through its queue, and relays what the
/// peer sends until the connection ends.
async fn serve_role(stream: UnixStream, endpoints: Endpoints, role: Served) {
    let (mut reader, writer) = stream.into_split();
    let queue = ViewerQueue::new();
    let writer = tokio::spawn(write_queued(writer, queue.clone()));
    let (reply, opened) = oneshot::channel();
    let opening = Opening {
        role,
        queue,
        writer,
        reply,
    };
    if endpoints
        .requests
        .send(Request::Open(opening))
        .await
        .is_err()
    {
        return;
    }
    let Ok(id) = opened.await else {
        return;
    };

    let mut viewing = role == Served::DesktopViewer;
    loop {
        let request = match protocol::read_message(&mut reader).await {
            Ok(Some(Message::Input(bytes))) if viewing => {
                let _ = endpoints.input.send(bytes);
                continue;
            }
            Ok(Some(Message::ViewerSize(size))) if viewing => Request::ViewerSize { id, size },
            Ok(Some(Message::Join)) if !viewing => {
                viewing = true;
                Request::Join { id }
            }
            Ok(Some(_)) => continue,
            Ok(None) | Err(_) => break,
        };
        if endpoints.requests.send(request).await.is_err() {
            return;
        }
    }
    let _ = endpoints.requests.send(Request::Closed { id }).await;
}

/// Writes what the session queues for the connection, until the queue is closed and drained. A
/// connection that cannot be written to takes nothing more.
async fn write_queued(mut writer: OwnedWriteHalf, queue: ViewerQueue) {
    while let Some(message) = queue.pop().await {
        if protocol::write_message(&mut writer, &message)
            .await
            .is_err()
        {
            queue.discard();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { cols: 80, rows: 24 };

    struct Fixture {
        peer: UnixStream,
        requests: mpsc::Receiver<Request>,
        input: mpsc::UnboundedReceiver<Vec<u8>>,
        serving: JoinHandle<()>,
    }

    fn start() -> Fixture {
        let (peer, host) = UnixStream::pair().unwrap();
        let (requests, requests_queue) = mpsc::channel(8);
        let (input, input_queue) = mpsc::unbounded_channel();
        Fixture {
            peer,
            requests: requests_queue,
            input: input_queue,
            serving: tokio::spawn(serve(host, Endpoints { requests, input })),
        }
    }

    /// Opens the connection in `role`, answers the session's part as id `id` with `first` queued,
    /// and gives the connection's queue.
    async fn open(served: &mut Fixture, role: Role, id: u64, first: Message) -> ViewerQueue {
        protocol::open(&mut served.peer, &Hello::new(role))
            .await
            .unwrap();
        let Some(Request::Open(opening)) = served.requests.recv().await else {
            panic!("the connection did not open");
        };
        opening.queue.push(first);
        opening.reply.send(ViewerId(id)).unwrap();
        opening.queue
    }

    async fn send(peer: &mut UnixStream, message: Message) {
        protocol::write_message(peer, &message).await.unwrap();
    }

    #[tokio::test]
    async fn a_role_that_is_not_served_is_refused_and_the_connection_closed() {
        for role in [Role::Listing, Role::Detach, Role::Unknown] {
            let mut served = start();

            protocol::open(&mut served.peer, &Hello::new(role))
                .await
                .unwrap();
            let refusal = protocol::read_message(&mut served.peer).await.unwrap();
            let closed = protocol::read_message(&mut served.peer).await.unwrap();

            assert_eq!(
                refusal,
                Some(Message::Refused {
                    reason: "unknown role".to_owned()
                }),
                "{role:?}"
            );
            assert_eq!(closed, None, "{role:?}");
            served.serving.await.unwrap();
            assert!(served.requests.try_recv().is_err(), "{role:?}");
        }
    }

    #[tokio::test]
    async fn a_served_role_is_handed_to_the_session_which_writes_first() {
        for (role, served_as) in [
            (Role::DesktopViewer, Served::DesktopViewer),
            (Role::Server, Served::Server),
        ] {
            let mut served = start();
            protocol::open(&mut served.peer, &Hello::new(role))
                .await
                .unwrap();

            let Some(Request::Open(opening)) = served.requests.recv().await else {
                panic!("the connection did not open");
            };
            assert_eq!(opening.role, served_as);
            opening.queue.push(Message::Size(SIZE));
            opening.reply.send(ViewerId(1)).unwrap();

            assert_eq!(
                protocol::read_message(&mut served.peer).await.unwrap(),
                Some(Message::Size(SIZE))
            );
        }
    }

    #[tokio::test]
    async fn a_desktop_viewer_relays_input_and_sizes_and_reports_when_it_closes() {
        let mut served = start();
        open(&mut served, Role::DesktopViewer, 4, Message::Size(SIZE)).await;

        send(&mut served.peer, Message::Input(b"ls\r".to_vec())).await;
        send(&mut served.peer, Message::ViewerSize(SIZE)).await;
        drop(served.peer);

        assert_eq!(served.input.recv().await, Some(b"ls\r".to_vec()));
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::ViewerSize {
                id: ViewerId(4),
                size: SIZE
            })
        ));
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Closed { id: ViewerId(4) })
        ));
        served.serving.await.unwrap();
    }

    #[tokio::test]
    async fn a_server_connection_is_a_viewer_only_after_its_first_join() {
        let mut served = start();
        open(&mut served, Role::Server, 2, Message::Size(SIZE)).await;

        send(&mut served.peer, Message::Input(b"early".to_vec())).await;
        send(&mut served.peer, Message::ViewerSize(SIZE)).await;
        send(&mut served.peer, Message::Join).await;
        send(&mut served.peer, Message::Join).await;
        send(&mut served.peer, Message::Input(b"late".to_vec())).await;
        drop(served.peer);

        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Join { id: ViewerId(2) })
        ));
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Closed { id: ViewerId(2) })
        ));
        served.serving.await.unwrap();
        assert_eq!(served.input.recv().await, Some(b"late".to_vec()));
        assert_eq!(served.input.recv().await, None);
    }

    #[tokio::test]
    async fn a_closed_queue_is_written_out_and_then_the_connection_ends() {
        let mut served = start();
        let queue = open(&mut served, Role::Server, 1, Message::Size(SIZE)).await;

        queue.push(Message::Exit { exit_code: 7 });
        queue.close();

        let mut received = Vec::new();
        while let Some(message) = protocol::read_message(&mut served.peer).await.unwrap() {
            received.push(message);
        }
        assert_eq!(
            received,
            [Message::Size(SIZE), Message::Exit { exit_code: 7 }]
        );
    }
}
