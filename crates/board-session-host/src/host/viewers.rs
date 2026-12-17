//! Who the session serves: the launching terminal, and every connection that was let in, with the
//! viewer each one became.

use std::collections::BTreeMap;

use tokio::task::JoinHandle;

use super::viewer_queue::{Pushed, ViewerQueue};
use crate::Size;
use crate::protocol::{MAX_PAYLOAD, Message, ViewerInfo, ViewerKind};
use crate::terminal::TerminalLink;

/// Identifies a connection, and the viewer it becomes, for the session's lifetime: ids are never
/// reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ViewerId(pub(super) u64);

/// The launching terminal's id.
const LAUNCHING: ViewerId = ViewerId(0);

struct Launching {
    link: TerminalLink,
    size: Option<Size>,
}

/// A connection on the control socket that the session serves.
pub(super) struct Connection {
    queue: ViewerQueue,
    writer: JoinHandle<()>,
    /// What the connection is as a viewer, once it has joined.
    viewer: Option<RemoteViewer>,
}

struct RemoteViewer {
    kind: ViewerKind,
    size: Option<Size>,
}

impl Connection {
    /// Queues `message` after everything queued, accepts nothing more, and gives the writer that
    /// ends once it has written it all.
    pub(super) fn close_after(self, message: Option<Message>) -> JoinHandle<()> {
        if let Some(message) = message {
            self.queue.push(message);
        }
        self.queue.close();
        self.writer
    }
}

/// What became of a message pushed to a viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Delivery {
    Queued,
    /// The viewer's queue overflowed and was emptied; the viewer needs a resynchronisation.
    Overflowed,
    /// The viewer is gone, and has been removed.
    Gone,
}

pub(super) struct Viewers {
    launching: Option<Launching>,
    /// The launching terminal after it let go: no longer a viewer, but still the session host's
    /// terminal.
    let_go: Option<TerminalLink>,
    connections: BTreeMap<ViewerId, Connection>,
    next: u64,
}

impl Viewers {
    pub(super) fn new(link: TerminalLink, size: Size) -> Self {
        Self {
            launching: Some(Launching {
                link,
                size: Some(size),
            }),
            let_go: None,
            connections: BTreeMap::new(),
            next: LAUNCHING.0 + 1,
        }
    }

    pub(super) fn launching(&self) -> Option<&TerminalLink> {
        self.launching.as_ref().map(|launching| &launching.link)
    }

    pub(super) fn launching_mut(&mut self) -> Option<&mut TerminalLink> {
        self.launching.as_mut().map(|launching| &mut launching.link)
    }

    pub(super) fn take_launching(&mut self) -> Option<TerminalLink> {
        self.launching.take().map(|launching| launching.link)
    }

    /// Makes the launching terminal let go: it stops being a viewer, but its link stays, for its
    /// input to be read, and is given here.
    pub(super) fn let_go_launching(&mut self) -> Option<&TerminalLink> {
        let link = self.take_launching()?;
        Some(&*self.let_go.insert(link))
    }

    pub(super) fn let_go_mut(&mut self) -> Option<&mut TerminalLink> {
        self.let_go.as_mut()
    }

    pub(super) fn take_let_go(&mut self) -> Option<TerminalLink> {
        self.let_go.take()
    }

    /// Remembers the launching terminal's size, if it is still attached.
    pub(super) fn set_launching_size(&mut self, size: Size) {
        if let Some(launching) = &mut self.launching {
            launching.size = Some(size);
        }
    }

    /// Registers a connection that has not joined yet, and gives its id.
    pub(super) fn connect(&mut self, queue: ViewerQueue, writer: JoinHandle<()>) -> ViewerId {
        let id = ViewerId(self.next);
        self.next += 1;
        self.connections.insert(
            id,
            Connection {
                queue,
                writer,
                viewer: None,
            },
        );
        id
    }

    /// Makes connection `id` a viewer of `kind`. Returns `false` for an unknown connection or one
    /// that already joined.
    pub(super) fn join(&mut self, id: ViewerId, kind: ViewerKind) -> bool {
        match self.connections.get_mut(&id) {
            Some(connection) if connection.viewer.is_none() => {
                connection.viewer = Some(RemoteViewer { kind, size: None });
                true
            }
            _ => false,
        }
    }

    /// Remembers the size viewer `id` reported, and gives its kind; `None` for a connection that is
    /// not a viewer.
    pub(super) fn set_size(&mut self, id: ViewerId, size: Size) -> Option<ViewerKind> {
        let viewer = self.connections.get_mut(&id)?.viewer.as_mut()?;
        viewer.size = Some(size);
        Some(viewer.kind)
    }

    /// The size viewer `id` last reported.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "nothing decides by a viewer's own size yet")
    )]
    pub(super) fn size(&self, id: ViewerId) -> Option<Size> {
        if id == LAUNCHING {
            return self.launching.as_ref()?.size;
        }
        self.connections.get(&id)?.viewer.as_ref()?.size
    }

    /// Removes connection `id`, dropping everything still queued for it.
    pub(super) fn remove(&mut self, id: ViewerId) {
        if let Some(connection) = self.connections.remove(&id) {
            connection.queue.discard();
        }
    }

    /// The kind of viewer connection `id` is; `None` for a connection that has not joined.
    pub(super) fn kind(&self, id: ViewerId) -> Option<ViewerKind> {
        Some(self.connections.get(&id)?.viewer.as_ref()?.kind)
    }

    /// Removes connection `id` at once, and queues `message`, if any, as the last thing it is sent
    /// before it ends. Nobody waits for it to be written.
    pub(super) fn let_go(&mut self, id: ViewerId, message: Option<Message>) {
        if let Some(connection) = self.connections.remove(&id) {
            drop(connection.close_after(message));
        }
    }

    /// Removes every desktop viewer that is a connection, and gives them.
    pub(super) fn take_desktop_connections(&mut self) -> Vec<Connection> {
        self.connections
            .extract_if(.., |_, connection| {
                connection
                    .viewer
                    .as_ref()
                    .is_some_and(|viewer| viewer.kind == ViewerKind::Desktop)
            })
            .map(|(_, connection)| connection)
            .collect()
    }

    /// Removes every connection, joined or not, and gives them.
    pub(super) fn take_connections(&mut self) -> Vec<Connection> {
        std::mem::take(&mut self.connections)
            .into_values()
            .collect()
    }

    /// Pushes `message` to connection `id`, joined or not; a connection that no longer takes
    /// messages is removed.
    pub(super) fn send(&mut self, id: ViewerId, message: Message) -> Delivery {
        let Some(connection) = self.connections.get(&id) else {
            return Delivery::Gone;
        };
        match connection.queue.push(message) {
            Pushed::Queued => Delivery::Queued,
            Pushed::Overflowed => Delivery::Overflowed,
            Pushed::Closed => {
                self.remove(id);
                Delivery::Gone
            }
        }
    }

    /// Pushes `message` to every remote viewer, and gives those whose queue overflowed.
    pub(super) fn broadcast(&mut self, message: &Message) -> Vec<ViewerId> {
        let mut overflowed = Vec::new();
        let mut gone = Vec::new();
        for (&id, connection) in &self.connections {
            if connection.viewer.is_none() {
                continue;
            }
            match connection.queue.push(message.clone()) {
                Pushed::Queued => {}
                Pushed::Overflowed => overflowed.push(id),
                Pushed::Closed => gone.push(id),
            }
        }
        for id in gone {
            self.remove(id);
        }
        overflowed
    }

    /// Pushes `snapshot` to viewer `id` as `Snapshot` messages, after `Resync` when the viewer's
    /// pending output was dropped. A viewer that cannot take them all is let go.
    pub(super) fn send_snapshot(&mut self, id: ViewerId, resync: bool, snapshot: &[u8]) {
        let messages = resync
            .then_some(Message::Resync)
            .into_iter()
            .chain(snapshot_messages(snapshot));
        for message in messages {
            if self.send(id, message) != Delivery::Queued {
                self.remove(id);
                return;
            }
        }
    }

    /// Every viewer attached now, the launching terminal first.
    pub(super) fn info(&self) -> Vec<ViewerInfo> {
        let launching = self.launching.as_ref().map(|_| ViewerInfo {
            id: LAUNCHING.0,
            kind: ViewerKind::Desktop,
            launching: true,
        });
        let remote = self.connections.iter().filter_map(|(id, connection)| {
            connection.viewer.as_ref().map(|viewer| ViewerInfo {
                id: id.0,
                kind: viewer.kind,
                launching: false,
            })
        });
        launching.into_iter().chain(remote).collect()
    }
}

/// `snapshot` as `Snapshot` messages of at most [`MAX_PAYLOAD`] bytes each; an empty snapshot is
/// still one message.
fn snapshot_messages(snapshot: &[u8]) -> Vec<Message> {
    if snapshot.is_empty() {
        return vec![Message::Snapshot(Vec::new())];
    }
    snapshot
        .chunks(MAX_PAYLOAD)
        .map(|piece| Message::Snapshot(piece.to_vec()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;
    use crate::pty::Pty;

    const SIZE: Size = Size { cols: 80, rows: 24 };
    const SOON: Duration = Duration::from_secs(5);

    /// A launching terminal on a pseudo-terminal the test holds.
    fn link() -> (Pty, TerminalLink) {
        let pty = Pty::open(SIZE).unwrap();
        let slave = rustix::fs::open(
            pty.slave_path(),
            rustix::fs::OFlags::RDWR | rustix::fs::OFlags::NOCTTY,
            rustix::fs::Mode::empty(),
        )
        .unwrap();
        let link = TerminalLink::new(
            std::os::fd::AsFd::as_fd(&slave),
            std::os::fd::AsFd::as_fd(&slave),
        )
        .unwrap();
        (pty, link)
    }

    fn connect(viewers: &mut Viewers, queue: &ViewerQueue) -> ViewerId {
        viewers.connect(queue.clone(), tokio::spawn(async {}))
    }

    async fn drain(queue: &ViewerQueue) -> Vec<Message> {
        queue.close();
        let mut messages = Vec::new();
        while let Some(message) = timeout(SOON, queue.pop()).await.unwrap() {
            messages.push(message);
        }
        messages
    }

    fn info(id: u64, kind: ViewerKind, launching: bool) -> ViewerInfo {
        ViewerInfo {
            id,
            kind,
            launching,
        }
    }

    #[tokio::test]
    async fn ids_count_up_from_the_launching_terminal_and_are_never_reused() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);

        let first = connect(&mut viewers, &ViewerQueue::new());
        viewers.remove(first);
        let second = connect(&mut viewers, &ViewerQueue::new());

        assert_eq!((first, second), (ViewerId(1), ViewerId(2)));
    }

    #[tokio::test]
    async fn the_launching_terminal_and_joined_connections_are_listed() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let desktop = connect(&mut viewers, &ViewerQueue::new());
        let _waiting = connect(&mut viewers, &ViewerQueue::new());
        let browser = connect(&mut viewers, &ViewerQueue::new());
        assert!(viewers.join(desktop, ViewerKind::Desktop));
        assert!(viewers.join(browser, ViewerKind::Browser));

        assert_eq!(
            viewers.info(),
            [
                info(0, ViewerKind::Desktop, true),
                info(1, ViewerKind::Desktop, false),
                info(3, ViewerKind::Browser, false),
            ]
        );

        drop(viewers.take_launching());
        assert_eq!(
            viewers.info(),
            [
                info(1, ViewerKind::Desktop, false),
                info(3, ViewerKind::Browser, false),
            ]
        );
    }

    #[tokio::test]
    async fn a_second_join_is_ignored() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let id = connect(&mut viewers, &ViewerQueue::new());

        assert!(viewers.join(id, ViewerKind::Browser));
        assert!(!viewers.join(id, ViewerKind::Desktop));
        assert!(!viewers.join(ViewerId(9), ViewerKind::Desktop));
        assert_eq!(viewers.info()[1], info(id.0, ViewerKind::Browser, false));
    }

    #[tokio::test]
    async fn a_size_is_remembered_only_for_a_viewer() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let waiting = connect(&mut viewers, &ViewerQueue::new());
        let browser = connect(&mut viewers, &ViewerQueue::new());
        viewers.join(browser, ViewerKind::Browser);

        let size = Size {
            cols: 100,
            rows: 30,
        };

        assert_eq!(viewers.set_size(waiting, size), None);
        assert_eq!(viewers.set_size(browser, size), Some(ViewerKind::Browser));
        assert_eq!(viewers.size(waiting), None);
        assert_eq!(viewers.size(browser), Some(size));
        assert_eq!(viewers.size(LAUNCHING), Some(SIZE));
        viewers.set_launching_size(size);
        assert_eq!(viewers.size(LAUNCHING), Some(size));
    }

    #[tokio::test]
    async fn output_reaches_every_viewer_but_no_connection_that_has_not_joined() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let (joined, waiting) = (ViewerQueue::new(), ViewerQueue::new());
        let joined_id = connect(&mut viewers, &joined);
        connect(&mut viewers, &waiting);
        viewers.join(joined_id, ViewerKind::Desktop);

        let overflowed = viewers.broadcast(&Message::Output(b"out".to_vec()));

        assert_eq!(overflowed, []);
        assert_eq!(drain(&joined).await, [Message::Output(b"out".to_vec())]);
        assert_eq!(drain(&waiting).await, []);
    }

    #[tokio::test]
    async fn an_overflow_resynchronises_only_the_viewer_that_overflowed() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let slow = ViewerQueue::with_budget(200);
        let fast = ViewerQueue::new();
        let slow_id = connect(&mut viewers, &slow);
        let fast_id = connect(&mut viewers, &fast);
        viewers.join(slow_id, ViewerKind::Browser);
        viewers.join(fast_id, ViewerKind::Desktop);
        let first = Message::Output(vec![b'1'; 150]);
        let second = Message::Output(vec![b'2'; 150]);

        assert_eq!(viewers.broadcast(&first), []);
        let overflowed = viewers.broadcast(&second);
        assert_eq!(overflowed, [slow_id]);
        viewers.send_snapshot(slow_id, true, b"screen");

        assert_eq!(
            drain(&slow).await,
            [Message::Resync, Message::Snapshot(b"screen".to_vec())]
        );
        assert_eq!(drain(&fast).await, [first, second]);
    }

    #[tokio::test]
    async fn a_viewer_that_cannot_take_its_resynchronisation_is_let_go() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::with_budget(1);
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Browser);

        viewers.send_snapshot(id, true, b"screen");

        assert_eq!(viewers.info().len(), 1);
        assert_eq!(viewers.send(id, Message::Resync), Delivery::Gone);
    }

    #[tokio::test]
    async fn a_viewer_whose_queue_is_closed_is_removed_on_the_next_output() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Desktop);
        queue.discard();

        assert_eq!(viewers.broadcast(&Message::Output(b"x".to_vec())), []);

        assert_eq!(viewers.info().len(), 1);
    }

    #[test]
    fn a_long_snapshot_is_split_into_messages_of_the_largest_payload() {
        let snapshot = vec![b'x'; 2 * MAX_PAYLOAD + 1];

        let lengths: Vec<usize> = snapshot_messages(&snapshot)
            .iter()
            .map(|message| match message {
                Message::Snapshot(bytes) => bytes.len(),
                other => panic!("not a snapshot: {other:?}"),
            })
            .collect();

        assert_eq!(lengths, [MAX_PAYLOAD, MAX_PAYLOAD, 1]);
        assert_eq!(snapshot_messages(b""), [Message::Snapshot(Vec::new())]);
    }

    #[tokio::test]
    async fn closing_a_connection_queues_its_last_message_after_everything_else() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        connect(&mut viewers, &queue);
        queue.push(Message::Output(b"last output".to_vec()));

        let writers: Vec<JoinHandle<()>> = viewers
            .take_connections()
            .into_iter()
            .map(|connection| connection.close_after(Some(Message::Exit { exit_code: 3 })))
            .collect();

        assert_eq!(writers.len(), 1);
        assert_eq!(
            drain(&queue).await,
            [
                Message::Output(b"last output".to_vec()),
                Message::Exit { exit_code: 3 }
            ]
        );
    }

    #[tokio::test]
    async fn letting_go_of_the_desktop_viewers_leaves_every_other_connection() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let (first, second, browser, waiting) = (
            ViewerQueue::new(),
            ViewerQueue::new(),
            ViewerQueue::new(),
            ViewerQueue::new(),
        );
        let first_id = connect(&mut viewers, &first);
        let browser_id = connect(&mut viewers, &browser);
        let second_id = connect(&mut viewers, &second);
        connect(&mut viewers, &waiting);
        viewers.join(first_id, ViewerKind::Desktop);
        viewers.join(browser_id, ViewerKind::Browser);
        viewers.join(second_id, ViewerKind::Desktop);

        let desktop = viewers.take_desktop_connections();

        assert_eq!(desktop.len(), 2);
        assert_eq!(
            viewers.info(),
            [
                info(0, ViewerKind::Desktop, true),
                info(browser_id.0, ViewerKind::Browser, false),
            ]
        );
        assert_eq!(viewers.kind(browser_id), Some(ViewerKind::Browser));
        assert_eq!(viewers.kind(first_id), None);
        let writers: Vec<_> = desktop
            .into_iter()
            .map(|connection| {
                connection.close_after(Some(Message::Detached { desktop_viewers: 3 }))
            })
            .collect();
        assert_eq!(writers.len(), 2);
        let detached = [Message::Detached { desktop_viewers: 3 }];
        assert_eq!(drain(&first).await, detached);
        assert_eq!(drain(&second).await, detached);
        assert_eq!(viewers.broadcast(&Message::Output(b"x".to_vec())), []);
        assert_eq!(drain(&browser).await, [Message::Output(b"x".to_vec())]);
    }

    #[tokio::test]
    async fn a_connection_that_is_let_go_gets_its_last_message_and_nothing_after() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        queue.push(Message::Output(b"first".to_vec()));

        viewers.let_go(id, None);

        assert_eq!(viewers.send(id, Message::Resync), Delivery::Gone);
        assert_eq!(drain(&queue).await, [Message::Output(b"first".to_vec())]);
    }

    #[tokio::test]
    async fn the_launching_terminal_that_let_go_is_no_viewer_but_keeps_its_link() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let desktop = connect(&mut viewers, &ViewerQueue::new());
        viewers.join(desktop, ViewerKind::Desktop);

        assert!(viewers.let_go_launching().is_some());

        assert_eq!(
            viewers.info(),
            [info(desktop.0, ViewerKind::Desktop, false)]
        );
        assert!(viewers.launching().is_none());
        assert!(viewers.let_go_mut().is_some());
        assert!(viewers.let_go_launching().is_none());
        assert!(viewers.take_launching().is_none());
        assert!(viewers.take_let_go().is_some());
        assert!(viewers.let_go_mut().is_none());
    }
}
