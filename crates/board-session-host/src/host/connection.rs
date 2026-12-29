//! Connections on the control socket: the handshake, and serving each role on behalf of the
//! session's event loop.

use std::sync::Arc;
use std::time::Duration;

use board_core::session_tag::SessionTag;
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::viewer_queue::ViewerQueue;
use super::viewers::ViewerId;
use crate::Size;
use crate::protocol::{self, Hello, Message, Role};
use crate::secret::SecretDigest;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);
/// How long accepting pauses after a failure, such as running out of descriptors.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// What a connection asks of the session's event loop.
#[derive(Debug)]
pub(super) enum Request {
    Open(Opening),
    /// A viewer's input for the program.
    Input {
        id: ViewerId,
        bytes: Vec<u8>,
    },
    /// A browser viewer asks to own the session size, at this size.
    TakeSize {
        id: ViewerId,
        size: Size,
    },
    /// A browser viewer gives the session size up.
    ReleaseSize {
        id: ViewerId,
    },
    /// A server connection becomes a browser viewer.
    Join {
        id: ViewerId,
    },
    ViewerSize {
        id: ViewerId,
        size: Size,
    },
    /// A viewer's whole message for the message box.
    Message {
        id: ViewerId,
        text: String,
    },
    /// The board server's own message for the program, which is no viewer's.
    Deliver {
        text: String,
    },
    /// The board server says which tag the session has from now on.
    Tag {
        tag: Option<SessionTag>,
    },
    /// A browser viewer asks to be told once its earlier requests are handled.
    ConfirmHandled {
        id: ViewerId,
    },
    /// A control connection asks the session to let go of its desktop viewers.
    Detach {
        id: ViewerId,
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
    /// Is told about the session and then closed.
    Listing,
    /// Is told about the session, then makes requests of it until it closes.
    Detach,
}

/// A connection that completed its handshake in a role the session serves.
#[derive(Debug)]
pub(super) struct Opening {
    pub(super) role: Served,
    /// The process that connected, when the kernel tells it.
    pub(super) peer_pid: Option<u32>,
    /// The connection's outgoing queue, drained by `writer`.
    pub(super) queue: ViewerQueue,
    pub(super) writer: JoinHandle<()>,
    /// The connection's id.
    pub(super) reply: oneshot::Sender<ViewerId>,
}

/// Accepts connections for as long as it runs, serving each one that comes from this user, and
/// hands what they ask to `requests`. `session_key` is the digest of the program's session key, if it
/// was given one.
pub(super) async fn accept_connections(
    listener: UnixListener,
    session_key: Option<SecretDigest>,
    requests: mpsc::Sender<Request>,
) {
    let uid = rustix::process::getuid().as_raw();
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                if stream
                    .peer_cred()
                    .is_ok_and(|credentials| credentials.uid() == uid)
                {
                    tokio::spawn(serve(stream, session_key, requests.clone()));
                }
            }
            Err(_) => tokio::time::sleep(ACCEPT_BACKOFF).await,
        }
    }
}

/// Serves one connection until it ends.
pub(super) async fn serve(
    mut stream: UnixStream,
    session_key: Option<SecretDigest>,
    requests: mpsc::Sender<Request>,
) {
    let ours = Hello::new(Role::SessionHost);
    let handshake = timeout(HANDSHAKE_TIMEOUT, protocol::accept(&mut stream, &ours));
    let Ok(Ok(opened)) = handshake.await else {
        return;
    };
    match opened.peer.role {
        Role::DesktopViewer => serve_role(stream, requests, Served::DesktopViewer).await,
        Role::Server => serve_role(stream, requests, Served::Server).await,
        Role::Listing => serve_role(stream, requests, Served::Listing).await,
        Role::Detach => serve_role(stream, requests, Served::Detach).await,
        Role::SessionKey => {
            let answer = match session_key {
                Some(digest) => Message::SessionKey { digest },
                None => Message::Refused {
                    reason: "this session has no session key".to_owned(),
                },
            };
            answer_and_close(stream, &answer).await;
        }
        Role::SessionHost | Role::Unknown => {
            let refused = Message::Refused {
                reason: "unknown role".to_owned(),
            };
            answer_and_close(stream, &refused).await;
        }
    }
}

/// Serves a connection that the session has no part in.
async fn answer_and_close(mut stream: UnixStream, answer: &Message) {
    let _ = timeout(ANSWER_TIMEOUT, protocol::write_message(&mut stream, answer)).await;
}

/// Hands the connection to the session, which writes to it through its queue, and relays what the
/// peer sends until the connection ends.
async fn serve_role(stream: UnixStream, requests: mpsc::Sender<Request>, role: Served) {
    let peer_pid = stream
        .peer_cred()
        .ok()
        .and_then(|credentials| credentials.pid())
        .and_then(|pid| u32::try_from(pid).ok());
    let (mut reader, writer) = stream.into_split();
    let queue = ViewerQueue::new();
    let drained = Arc::new(Notify::new());
    let writer = tokio::spawn(write_queued(writer, queue.clone(), Arc::clone(&drained)));
    let (reply, opened) = oneshot::channel();
    let opening = Opening {
        role,
        peer_pid,
        queue,
        writer,
        reply,
    };
    if requests.send(Request::Open(opening)).await.is_err() {
        return;
    }
    let Ok(id) = opened.await else {
        return;
    };

    // The connection ends once the session has closed it and everything queued is written,
    // without waiting for the peer to close its end.
    let mut viewing = role == Served::DesktopViewer;
    loop {
        let message = tokio::select! {
            message = protocol::read_message(&mut reader) => message,
            () = drained.notified() => break,
        };
        let request = match message {
            Ok(Some(Message::Input(bytes))) if viewing => Request::Input { id, bytes },
            Ok(Some(Message::ViewerSize(size))) if viewing => Request::ViewerSize { id, size },
            Ok(Some(Message::TakeSize(size))) if viewing && role == Served::Server => {
                Request::TakeSize { id, size }
            }
            Ok(Some(Message::ReleaseSize)) if viewing && role == Served::Server => {
                Request::ReleaseSize { id }
            }
            Ok(Some(Message::Message { text })) if viewing && role == Served::Server => {
                Request::Message { id, text }
            }
            Ok(Some(Message::Deliver { text })) if !viewing && role == Served::Server => {
                Request::Deliver { text }
            }
            Ok(Some(Message::SessionTag { tag })) if !viewing && role == Served::Server => {
                Request::Tag { tag }
            }
            // Answered by the event loop: only there do the requests of all connections have an
            // order.
            Ok(Some(Message::ConfirmHandled)) if viewing && role == Served::Server => {
                Request::ConfirmHandled { id }
            }
            Ok(Some(Message::Join)) if role == Served::Server && !viewing => {
                viewing = true;
                Request::Join { id }
            }
            Ok(Some(Message::Detach)) if role == Served::Detach => Request::Detach { id },
            Ok(Some(_)) => continue,
            Ok(None) | Err(_) => break,
        };
        if requests.send(request).await.is_err() {
            return;
        }
    }
    let _ = requests.send(Request::Closed { id }).await;
}

/// Writes what the session queues for the connection, until the queue is closed and drained, and
/// then notifies `drained`. A connection that cannot be written to takes nothing more.
async fn write_queued(mut writer: OwnedWriteHalf, queue: ViewerQueue, drained: Arc<Notify>) {
    while let Some(message) = queue.pop().await {
        if protocol::write_message(&mut writer, &message)
            .await
            .is_err()
        {
            queue.discard();
            return;
        }
    }
    drained.notify_one();
}

#[cfg(test)]
mod tests {
    use std::net::Shutdown;

    use super::*;
    use crate::host::viewer_queue::Pushed;
    use crate::secret::SessionKey;
    use crate::socket_dir::SessionName;
    use crate::{session_key, test_support};

    const SIZE: Size = Size { cols: 80, rows: 24 };

    struct Fixture {
        peer: UnixStream,
        requests: mpsc::Receiver<Request>,
        session_key: SecretDigest,
        serving: JoinHandle<()>,
    }

    fn start() -> Fixture {
        let (peer, host) = UnixStream::pair().unwrap();
        let (requests, requests_queue) = mpsc::channel(8);
        let session_key = SessionKey::random().unwrap().digest();
        Fixture {
            peer,
            requests: requests_queue,
            session_key,
            serving: tokio::spawn(serve(host, Some(session_key), requests)),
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
        for role in [Role::Unknown, Role::SessionHost] {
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
    async fn the_session_key_role_is_refused_by_a_session_without_a_key() {
        let fixture = test_support::Fixture::new();
        let api = test_support::name("api");
        let _claim = fixture.dir.claim(&api).unwrap();
        let listener = fixture.bind(&api);
        listener.set_nonblocking(true).unwrap();
        let (requests, _requests_queue) = mpsc::channel(8);
        let accepting = tokio::spawn(accept_connections(
            UnixListener::from_std(listener).unwrap(),
            None,
            requests,
        ));

        let mut asking = UnixStream::connect(fixture.dir.socket_path(&api))
            .await
            .unwrap();
        protocol::open(&mut asking, &Hello::new(Role::SessionKey))
            .await
            .unwrap();
        let answer = protocol::read_message(&mut asking).await.unwrap();
        let answers = session_key::ask_all(&fixture.dir).await.unwrap();

        accepting.abort();
        assert!(
            matches!(answer, Some(Message::Refused { .. })),
            "{answer:?}"
        );
        assert!(answers.held.is_empty());
        assert_eq!(answers.unanswered, Vec::<SessionName>::new());
    }

    #[tokio::test]
    async fn the_session_key_role_is_told_the_digest_without_the_session() {
        let mut served = start();

        protocol::open(&mut served.peer, &Hello::new(Role::SessionKey))
            .await
            .unwrap();
        let answer = protocol::read_message(&mut served.peer).await.unwrap();
        let closed = protocol::read_message(&mut served.peer).await.unwrap();

        assert_eq!(
            answer,
            Some(Message::SessionKey {
                digest: served.session_key
            })
        );
        assert_eq!(closed, None);
        served.serving.await.unwrap();
        assert!(served.requests.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_served_role_is_handed_to_the_session_which_writes_first() {
        for (role, served_as) in [
            (Role::DesktopViewer, Served::DesktopViewer),
            (Role::Server, Served::Server),
            (Role::Listing, Served::Listing),
            (Role::Detach, Served::Detach),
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
        send(&mut served.peer, Message::TakeSize(SIZE)).await;
        drop(served.peer);

        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Input { id: ViewerId(4), bytes }) if bytes == b"ls\r"
        ));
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
        send(&mut served.peer, Message::TakeSize(SIZE)).await;
        drop(served.peer);

        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Join { id: ViewerId(2) })
        ));
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Input { id: ViewerId(2), bytes }) if bytes == b"late"
        ));
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::TakeSize {
                id: ViewerId(2),
                size: SIZE
            })
        ));
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Closed { id: ViewerId(2) })
        ));
        served.serving.await.unwrap();
    }

    #[tokio::test]
    async fn a_joined_server_connection_that_cannot_be_written_to_hands_on_all_it_reads() {
        const INPUTS: u8 = 20;
        let mut served = start();
        let queue = open(&mut served, Role::Server, 2, Message::Size(SIZE)).await;
        send(&mut served.peer, Message::Join).await;
        let peer = served.peer.into_std().unwrap();
        peer.shutdown(Shutdown::Read).unwrap();
        let mut peer = UnixStream::from_std(peer).unwrap();
        timeout(HANDSHAKE_TIMEOUT, async {
            while queue.push(Message::Size(SIZE)) != Pushed::Closed {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("a write to the peer fails");

        let sending = tokio::spawn(async move {
            for n in 0..INPUTS {
                send(&mut peer, Message::Input(vec![n])).await;
            }
        });

        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Join { id: ViewerId(2) })
        ));
        for n in 0..INPUTS {
            assert!(matches!(
                served.requests.recv().await,
                Some(Request::Input { id: ViewerId(2), bytes }) if bytes == [n]
            ));
        }
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Closed { id: ViewerId(2) })
        ));
        assert!(served.requests.recv().await.is_none());
        sending.await.unwrap();
        served.serving.await.unwrap();
    }

    #[tokio::test]
    async fn a_browser_viewers_message_for_the_message_box_is_a_request() {
        for (role, browser) in [(Role::DesktopViewer, false), (Role::Server, true)] {
            let mut served = start();
            open(&mut served, role, 3, Message::Size(SIZE)).await;

            send(
                &mut served.peer,
                Message::Message {
                    text: "early".to_owned(),
                },
            )
            .await;
            if browser {
                send(&mut served.peer, Message::Join).await;
            }
            send(
                &mut served.peer,
                Message::Message {
                    text: "hello".to_owned(),
                },
            )
            .await;
            drop(served.peer);

            let mut texts = Vec::new();
            while let Some(request) = served.requests.recv().await {
                if let Request::Message { id, text } = request {
                    assert_eq!(id, ViewerId(3));
                    texts.push(text);
                }
            }
            let expected: &[&str] = if browser { &["hello"] } else { &[] };
            assert_eq!(texts, expected, "{role:?}");
        }
    }

    #[tokio::test]
    async fn only_a_server_connection_that_has_not_joined_can_deliver() {
        for (role, join, delivers) in [
            (Role::Server, false, true),
            (Role::Server, true, false),
            (Role::DesktopViewer, false, false),
            (Role::Listing, false, false),
            (Role::Detach, false, false),
        ] {
            let mut served = start();
            open(&mut served, role, 7, Message::Size(SIZE)).await;

            if join {
                send(&mut served.peer, Message::Join).await;
            }
            for text in ["first", "second"] {
                send(
                    &mut served.peer,
                    Message::Deliver {
                        text: text.to_owned(),
                    },
                )
                .await;
            }
            drop(served.peer);

            let mut texts = Vec::new();
            while let Some(request) = served.requests.recv().await {
                if let Request::Deliver { text } = request {
                    texts.push(text);
                }
            }
            let expected: &[&str] = if delivers { &["first", "second"] } else { &[] };
            assert_eq!(texts, expected, "{role:?} {join}");
        }
    }

    #[tokio::test]
    async fn only_a_server_connection_that_has_not_joined_can_set_the_tag() {
        for (role, join, sets) in [
            (Role::Server, false, true),
            (Role::Server, true, false),
            (Role::DesktopViewer, false, false),
            (Role::Listing, false, false),
            (Role::Detach, false, false),
        ] {
            let mut served = start();
            open(&mut served, role, 7, Message::Size(SIZE)).await;

            if join {
                send(&mut served.peer, Message::Join).await;
            }
            let sent = [Some(SessionTag::Pink), None];
            for tag in sent {
                send(&mut served.peer, Message::SessionTag { tag }).await;
            }
            drop(served.peer);

            let mut tags = Vec::new();
            while let Some(request) = served.requests.recv().await {
                if let Request::Tag { tag } = request {
                    tags.push(tag);
                }
            }
            let expected: &[Option<SessionTag>] = if sets { &sent } else { &[] };
            assert_eq!(tags, expected, "{role:?} {join}");
        }
    }

    #[tokio::test]
    async fn only_a_browser_viewer_can_give_the_size_up() {
        for (role, join, gives_up) in [
            (Role::Server, true, true),
            (Role::Server, false, false),
            (Role::DesktopViewer, false, false),
            (Role::Listing, false, false),
        ] {
            let mut served = start();
            open(&mut served, role, 6, Message::Size(SIZE)).await;

            if join {
                send(&mut served.peer, Message::Join).await;
            }
            send(&mut served.peer, Message::ReleaseSize).await;
            drop(served.peer);

            let mut given_up = 0;
            while let Some(request) = served.requests.recv().await {
                if let Request::ReleaseSize { id } = request {
                    assert_eq!(id, ViewerId(6));
                    given_up += 1;
                }
            }
            assert_eq!(given_up, usize::from(gives_up), "{role:?} {join}");
        }
    }

    #[tokio::test]
    async fn only_a_browser_viewer_can_ask_what_is_handled_and_does_so_in_order() {
        for (role, join, asks) in [
            (Role::Server, true, true),
            (Role::Server, false, false),
            (Role::DesktopViewer, false, false),
            (Role::Listing, false, false),
            (Role::Detach, false, false),
        ] {
            let mut served = start();
            open(&mut served, role, 6, Message::Size(SIZE)).await;

            if join {
                send(&mut served.peer, Message::Join).await;
            }
            send(&mut served.peer, Message::Input(b"before".to_vec())).await;
            send(&mut served.peer, Message::ConfirmHandled).await;
            send(&mut served.peer, Message::Input(b"after".to_vec())).await;
            drop(served.peer);

            let mut requests = Vec::new();
            while let Some(request) = served.requests.recv().await {
                match request {
                    Request::Input { bytes, .. } => requests.push(bytes),
                    Request::ConfirmHandled { id } => {
                        assert_eq!(id, ViewerId(6));
                        requests.push(b"confirm".to_vec());
                    }
                    _ => {}
                }
            }
            let asked = requests.iter().any(|request| request == b"confirm");
            assert_eq!(asked, asks, "{role:?} {join}");
            if asks {
                assert_eq!(requests, [&b"before"[..], b"confirm", b"after"]);
            }
        }
    }

    #[tokio::test]
    async fn only_a_detach_connection_can_ask_to_detach() {
        for (role, detaches) in [
            (Role::Detach, true),
            (Role::DesktopViewer, false),
            (Role::Server, false),
            (Role::Listing, false),
        ] {
            let mut served = start();
            open(&mut served, role, 5, Message::Size(SIZE)).await;

            send(&mut served.peer, Message::Detach).await;
            send(&mut served.peer, Message::Detach).await;
            drop(served.peer);

            let mut asked = 0;
            while let Some(request) = served.requests.recv().await {
                if let Request::Detach { id } = request {
                    assert_eq!(id, ViewerId(5));
                    asked += 1;
                }
            }
            assert_eq!(asked, if detaches { 2 } else { 0 }, "{role:?}");
        }
    }

    #[tokio::test]
    async fn a_connection_ends_once_its_queue_is_written_out_even_if_the_peer_stays() {
        let mut served = start();
        let queue = open(&mut served, Role::Listing, 1, Message::Size(SIZE)).await;

        queue.close();

        served.serving.await.unwrap();
        assert!(matches!(
            served.requests.recv().await,
            Some(Request::Closed { id: ViewerId(1) })
        ));
        assert_eq!(
            protocol::read_message(&mut served.peer).await.unwrap(),
            Some(Message::Size(SIZE))
        );
        assert_eq!(
            protocol::read_message(&mut served.peer).await.unwrap(),
            None
        );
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
