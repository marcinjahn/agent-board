//! Who the session serves: the launching terminal, and every connection that was let in, with the
//! viewer each one became, and which of the viewers owns the session size.

use std::borrow::Cow;
use std::collections::BTreeMap;

use board_core::session_tag::SessionTag;
use tokio::task::JoinHandle;

use super::queries::Filtered;
use super::sizing::{Handover, SizeOwner};
use super::viewer_queue::{Pushed, ViewerQueue};
use crate::Size;
use crate::protocol::{MAX_PAYLOAD, Message, ViewerInfo, ViewerKind};
use crate::tag_edge::{self, TagEdge};
use crate::terminal::{OutputPermit, TerminalGone, TerminalLink};

/// Identifies a connection, and the viewer it becomes, for the session's lifetime: ids are never
/// reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ViewerId(pub(super) u64);

/// The launching terminal's id.
pub(super) const LAUNCHING: ViewerId = ViewerId(0);

struct Launching {
    link: TerminalLink,
    size: Option<Size>,
    /// While the terminal is shown the notice instead of the program's output: what returns it from
    /// the modes it had when it was last shown the output to default ones.
    noticed: Option<Vec<u8>>,
    /// Bytes for the terminal that go before any later output, written as soon as it has room.
    waiting: Vec<u8>,
    /// What draws the tag edge in the terminal, while it shows one.
    edge: Option<TagEdge>,
}

/// A connection on the control socket that the session serves.
pub(super) struct Connection {
    queue: ViewerQueue,
    writer: JoinHandle<()>,
    peer_pid: Option<u32>,
    /// What the connection is as a viewer, once it has joined.
    viewer: Option<RemoteViewer>,
}

struct RemoteViewer {
    kind: ViewerKind,
    size: Option<Size>,
    /// Shown the notice instead of the program's output; only ever a desktop viewer.
    noticed: bool,
    /// What draws the tag edge in the viewer's terminal; only ever a desktop viewer's.
    edge: Option<TagEdge>,
}

impl Connection {
    /// Queues `message` after everything queued, or in place of it when the queue has no room for
    /// it, accepts nothing more, and gives the writer that ends once it has written it all. A
    /// terminal that shows the tag edge is given the held row back first, in the same step.
    pub(super) fn close_after(self, message: Option<Message>) -> JoinHandle<()> {
        let leaving = self
            .viewer
            .and_then(|viewer| viewer.edge)
            .map(|edge| Message::Output(edge.leave()));
        let last: Vec<Message> = leaving.into_iter().chain(message).collect();
        if !last.is_empty() {
            self.queue.push_replacing(last);
        }
        self.queue.close();
        self.writer
    }

    fn is_desktop_viewer(&self) -> bool {
        self.kind() == Some(ViewerKind::Desktop)
    }

    fn kind(&self) -> Option<ViewerKind> {
        self.viewer.as_ref().map(|viewer| viewer.kind)
    }
}

/// What a viewer is shown of the program's screen when it is caught up.
#[derive(Debug, Clone, Copy)]
pub(super) enum Screen<'a> {
    /// What brings a terminal of default modes to the session's current screen.
    Snapshot(&'a [u8]),
    /// The notice that a desktop viewer too small for the session is shown instead.
    Notice(&'a [u8]),
}

impl<'a> Screen<'a> {
    fn bytes(self) -> &'a [u8] {
        match self {
            Self::Snapshot(bytes) | Self::Notice(bytes) => bytes,
        }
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
    /// Kept here so that it never names a viewer that is gone.
    owner: SizeOwner,
    /// The changes of the size owner made by viewers leaving, until the session takes them.
    owners_left: Vec<Handover>,
    /// The connections that were viewers and left, until the session takes them.
    left: Vec<ViewerId>,
    tag: Option<SessionTag>,
}

impl Viewers {
    pub(super) fn new(link: TerminalLink, size: Size) -> Self {
        Self {
            launching: Some(Launching {
                link,
                size: Some(size),
                noticed: None,
                waiting: Vec::new(),
                edge: None,
            }),
            owner: SizeOwner::launched(),
            ..Self::without_launching()
        }
    }

    /// The viewers of a session that no terminal launched: none yet.
    pub(super) fn without_launching() -> Self {
        Self {
            launching: None,
            let_go: None,
            connections: BTreeMap::new(),
            next: LAUNCHING.0 + 1,
            owner: SizeOwner::unowned(),
            owners_left: Vec::new(),
            left: Vec::new(),
            tag: None,
        }
    }

    pub(super) fn owner(&self) -> SizeOwner {
        self.owner
    }

    pub(super) fn owner_mut(&mut self) -> &mut SizeOwner {
        &mut self.owner
    }

    /// Takes the changes of the size owner made by viewers leaving since this was last called, in
    /// the order they happened.
    pub(super) fn take_owners_left(&mut self) -> Vec<Handover> {
        std::mem::take(&mut self.owners_left)
    }

    /// Takes the viewers on a connection that left since this was last called.
    pub(super) fn take_viewers_left(&mut self) -> Vec<ViewerId> {
        std::mem::take(&mut self.left)
    }

    /// The viewer sent the program's terminal queries: the size owner.
    pub(super) fn responder(&self) -> Option<ViewerId> {
        self.owner.owner()
    }

    pub(super) fn launching(&self) -> Option<&TerminalLink> {
        self.launching.as_ref().map(|launching| &launching.link)
    }

    pub(super) fn launching_mut(&mut self) -> Option<&mut TerminalLink> {
        self.launching.as_mut().map(|launching| &mut launching.link)
    }

    /// Removes the launching terminal, and gives its link with the bytes still waiting for it, which
    /// end with what gives the held row back where it shows the tag edge.
    pub(super) fn take_launching(&mut self) -> Option<(TerminalLink, Vec<u8>)> {
        let launching = self.launching.take()?;
        self.owners_left
            .extend(self.owner.left(LAUNCHING, ViewerKind::Desktop));
        let mut waiting = launching.waiting;
        if let Some(edge) = launching.edge {
            waiting.extend(edge.leave());
        }
        Some((launching.link, waiting))
    }

    /// Makes the launching terminal let go: it stops being a viewer, but its link stays, for its
    /// input to be read, and is given here with the bytes still waiting for it.
    pub(super) fn let_go_launching(&mut self) -> Option<(&TerminalLink, Vec<u8>)> {
        let (link, waiting) = self.take_launching()?;
        Some((&*self.let_go.insert(link), waiting))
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

    /// Room for the program's next output in the launching terminal's queue, while it is attached
    /// and shown the output.
    pub(super) fn output_room(
        &self,
    ) -> Option<impl Future<Output = Result<OutputPermit, TerminalGone>> + use<>> {
        let launching = self
            .launching
            .as_ref()
            .filter(|launching| launching.noticed.is_none())?;
        Some(launching.link.reserve())
    }

    /// Room in the launching terminal's queue for the bytes waiting for it, while there are any.
    pub(super) fn waiting_room(
        &self,
    ) -> Option<impl Future<Output = Result<OutputPermit, TerminalGone>> + use<>> {
        let launching = self
            .launching
            .as_ref()
            .filter(|launching| !launching.waiting.is_empty())?;
        Some(launching.link.reserve())
    }

    /// Queues `bytes` for the launching terminal, to be written as soon as it has room and before
    /// any later output. Nothing waits for the terminal.
    pub(super) fn queue_for_launching(&mut self, bytes: &[u8]) {
        if let Some(launching) = &mut self.launching {
            launching.waiting.extend_from_slice(bytes);
        }
    }

    /// Queues a step of the program's output for the launching terminal, while it is shown the
    /// output, as [`queue_for_launching`](Self::queue_for_launching) does.
    pub(super) fn queue_output_for_launching(&mut self, output: &Filtered) {
        let responder = self.responder() == Some(LAUNCHING);
        if let Some(launching) = self
            .launching
            .as_mut()
            .filter(|launching| launching.noticed.is_none())
        {
            launching.waiting.extend_from_slice(&output_through(
                &mut launching.edge,
                share(output, responder),
            ));
        }
    }

    /// Writes the bytes waiting for the launching terminal and then `output`, in the room held.
    pub(super) fn write_launching(&mut self, room: OutputPermit, output: &[u8]) {
        let Some(launching) = &mut self.launching else {
            return;
        };
        let mut bytes = std::mem::take(&mut launching.waiting);
        bytes.extend_from_slice(&output_through(&mut launching.edge, output));
        if !bytes.is_empty() {
            room.write(bytes);
        }
    }

    /// Registers a connection that process `peer_pid` made and that has not joined yet, and gives
    /// its id.
    pub(super) fn connect(
        &mut self,
        queue: ViewerQueue,
        writer: JoinHandle<()>,
        peer_pid: Option<u32>,
    ) -> ViewerId {
        let id = ViewerId(self.next);
        self.next += 1;
        self.connections.insert(
            id,
            Connection {
                queue,
                writer,
                peer_pid,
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
                connection.viewer = Some(RemoteViewer {
                    kind,
                    size: None,
                    noticed: false,
                    edge: None,
                });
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
    pub(super) fn size(&self, id: ViewerId) -> Option<Size> {
        if id == LAUNCHING {
            return self.launching.as_ref()?.size;
        }
        self.connections.get(&id)?.viewer.as_ref()?.size
    }

    /// Whether viewer `id` is shown the notice instead of the program's output.
    pub(super) fn noticed(&self, id: ViewerId) -> bool {
        if id == LAUNCHING {
            return self
                .launching
                .as_ref()
                .is_some_and(|launching| launching.noticed.is_some());
        }
        self.remote(id).is_some_and(|viewer| viewer.noticed)
    }

    /// Starts showing desktop viewer `id` the notice instead of the program's output. `reset`
    /// returns a terminal from the modes the output set so far to default ones: the launching
    /// terminal is written it before it is caught up, as an attached viewer resets its own terminal
    /// on `Resync`.
    pub(super) fn start_notice(&mut self, id: ViewerId, reset: Vec<u8>) {
        if id == LAUNCHING {
            if let Some(launching) = &mut self.launching {
                launching.noticed = Some(reset);
            }
        } else if let Some(viewer) = self.remote_desktop_mut(id) {
            viewer.noticed = true;
        }
    }

    /// Shows desktop viewer `id` `notice`: the launching terminal is written it directly, an
    /// attached viewer gets it as output, and is to be resynchronised when that overflowed its
    /// queue.
    pub(super) fn show_notice(&mut self, id: ViewerId, notice: Vec<u8>) -> Delivery {
        let notice = match self.edge_mut(id) {
            Some(edge) => screen_through(edge, &notice).into_owned(),
            None => notice,
        };
        self.write_to_desktop_viewer(id, notice)
    }

    /// Stops showing desktop viewer `id` the notice, and catches it up with `screen`: the launching
    /// terminal is written its reset and the screen directly, an attached viewer gets `Resync` and
    /// the screen as `Snapshot` messages.
    pub(super) fn end_notice(&mut self, id: ViewerId, screen: &[u8]) {
        if id == LAUNCHING {
            if let Some(reset) = self
                .launching
                .as_mut()
                .and_then(|launching| launching.noticed.take())
            {
                self.queue_for_launching(&reset);
                self.queue_screen_for_launching(screen);
            }
        } else if let Some(viewer) = self.remote_desktop_mut(id) {
            viewer.noticed = false;
            let screen = screen_through(&mut viewer.edge, screen);
            let messages = [Message::Resync]
                .into_iter()
                .chain(snapshot_messages(&screen))
                .collect();
            self.queue_replacing(id, messages);
        }
    }

    /// Shows desktop viewer `id` `screen` from default modes on, whatever its terminal showed
    /// before. `reset` returns a terminal from the modes the output set so far to default ones, as
    /// for [`start_notice`](Self::start_notice). An attached viewer is caught up with the session
    /// `size` as well.
    pub(super) fn draw_anew(
        &mut self,
        id: ViewerId,
        reset: Vec<u8>,
        size: Size,
        screen: Screen<'_>,
    ) {
        let notice = matches!(screen, Screen::Notice(_));
        if id != LAUNCHING {
            if let Some(viewer) = self.remote_desktop_mut(id) {
                viewer.noticed = notice;
                self.catch_up(id, true, size, screen);
            }
            return;
        }
        let Some(launching) = &mut self.launching else {
            return;
        };
        let reset = launching.noticed.take().unwrap_or(reset);
        launching.waiting.extend_from_slice(&reset);
        launching.noticed = notice.then_some(reset);
        self.queue_screen_for_launching(screen.bytes());
    }

    /// The tag of the session.
    pub(super) fn tag(&self) -> Option<SessionTag> {
        self.tag
    }

    /// Gives the session another tag or none. The viewers' tag edges follow with
    /// [`fit_tag_edge`](Self::fit_tag_edge).
    pub(super) fn set_tag(&mut self, tag: Option<SessionTag>) {
        self.tag = tag;
    }

    /// The size viewer `id` counts with towards the session's: the one it reported, without the
    /// held row where it shows the tag edge.
    pub(super) fn counted_size(&self, id: ViewerId) -> Option<Size> {
        let size = self.size(id)?;
        Some(match self.edge_for(id) {
            Some(_) => Size {
                rows: size.rows - 1,
                ..size
            },
            None => size,
        })
    }

    /// The size and the tag of the tag edge that viewer `id` is to show: a desktop viewer of a
    /// session with a tag shows one if its terminal has room.
    fn edge_for(&self, id: ViewerId) -> Option<(Size, SessionTag)> {
        let tag = self.tag?;
        let size = self.size(id).filter(|&size| tag_edge::has_room(size))?;
        (self.kind(id)? == ViewerKind::Desktop).then_some((size, tag))
    }

    /// Brings viewer `id`'s tag edge in line with its size and the session's tag. A terminal that
    /// loses its tag edge is given the held row back; one that has it is to be drawn anew.
    pub(super) fn fit_tag_edge(&mut self, id: ViewerId) {
        let wanted = self.edge_for(id);
        let Some(edge) = self.edge_mut(id) else {
            return;
        };
        match wanted {
            Some((size, tag)) => match edge {
                // The screen drawn next covers what the change itself would have written.
                Some(edge) => drop(edge.change(size, tag)),
                None => *edge = Some(TagEdge::new(size, tag)),
            },
            None => {
                if let Some(edge) = edge.take() {
                    self.write_to_desktop_viewer(id, edge.leave());
                }
            }
        }
    }

    /// Draws every tag edge in the colour of the session's tag, and nothing else. Gives the viewers
    /// whose queue overflowed.
    pub(super) fn recolour_tag_edges(&mut self) -> Vec<ViewerId> {
        let mut overflowed = Vec::new();
        for id in self.desktop_viewers() {
            let Some((size, tag)) = self.edge_for(id) else {
                continue;
            };
            let Some(Some(edge)) = self.edge_mut(id) else {
                continue;
            };
            let line = edge.change(size, tag);
            if self.write_to_desktop_viewer(id, line) == Delivery::Overflowed {
                overflowed.push(id);
            }
        }
        overflowed
    }

    /// Where desktop viewer `id`'s tag edge is kept.
    fn edge_mut(&mut self, id: ViewerId) -> Option<&mut Option<TagEdge>> {
        if id == LAUNCHING {
            return self.launching.as_mut().map(|launching| &mut launching.edge);
        }
        self.remote_desktop_mut(id).map(|viewer| &mut viewer.edge)
    }

    /// Writes desktop viewer `id` `bytes` as they are.
    fn write_to_desktop_viewer(&mut self, id: ViewerId, bytes: Vec<u8>) -> Delivery {
        if id == LAUNCHING {
            self.queue_for_launching(&bytes);
            return Delivery::Queued;
        }
        self.send(id, Message::Output(bytes))
    }

    /// Queues a screen that the session host drew itself for the launching terminal, as
    /// [`queue_for_launching`](Self::queue_for_launching) does.
    fn queue_screen_for_launching(&mut self, screen: &[u8]) {
        if let Some(launching) = &mut self.launching {
            launching
                .waiting
                .extend_from_slice(&screen_through(&mut launching.edge, screen));
        }
    }

    fn remote_desktop_mut(&mut self, id: ViewerId) -> Option<&mut RemoteViewer> {
        self.connections
            .get_mut(&id)?
            .viewer
            .as_mut()
            .filter(|viewer| viewer.kind == ViewerKind::Desktop)
    }

    /// Every desktop viewer attached now, the launching terminal first.
    pub(super) fn desktop_viewers(&self) -> Vec<ViewerId> {
        let launching = self.launching.as_ref().map(|_| LAUNCHING);
        let remote = self
            .connections
            .iter()
            .filter(|(_, connection)| connection.is_desktop_viewer())
            .map(|(&id, _)| id);
        launching.into_iter().chain(remote).collect()
    }

    /// Whether any desktop viewer is attached.
    pub(super) fn has_desktop_viewer(&self) -> bool {
        self.launching.is_some() || self.connections.values().any(Connection::is_desktop_viewer)
    }

    /// Whether any viewer is attached.
    pub(super) fn is_any_attached(&self) -> bool {
        self.launching.is_some()
            || self
                .connections
                .values()
                .any(|connection| connection.viewer.is_some())
    }

    /// The process that made connection `id`.
    pub(super) fn peer_pid(&self, id: ViewerId) -> Option<u32> {
        self.connections.get(&id)?.peer_pid
    }

    /// Removes connection `id`, dropping everything still queued for it.
    pub(super) fn remove(&mut self, id: ViewerId) {
        if let Some(connection) = self.connections.remove(&id) {
            self.connection_left(id, &connection);
            connection.queue.discard();
        }
    }

    /// The kind of viewer `id` is; `None` for a connection that has not joined.
    pub(super) fn kind(&self, id: ViewerId) -> Option<ViewerKind> {
        if id == LAUNCHING {
            return self.launching.as_ref().map(|_| ViewerKind::Desktop);
        }
        Some(self.remote(id)?.kind)
    }

    fn remote(&self, id: ViewerId) -> Option<&RemoteViewer> {
        self.connections.get(&id)?.viewer.as_ref()
    }

    /// Removes connection `id` at once, and queues `message`, if any, as the last thing it is sent
    /// before it ends. Nobody waits for it to be written.
    pub(super) fn let_go(&mut self, id: ViewerId, message: Option<Message>) {
        if let Some(connection) = self.connections.remove(&id) {
            self.connection_left(id, &connection);
            drop(connection.close_after(message));
        }
    }

    /// Removes every desktop viewer that is a connection, and gives them.
    pub(super) fn take_desktop_connections(&mut self) -> Vec<Connection> {
        let taken: Vec<(ViewerId, Connection)> = self
            .connections
            .extract_if(.., |_, connection| connection.is_desktop_viewer())
            .collect();
        taken
            .into_iter()
            .map(|(id, connection)| {
                self.connection_left(id, &connection);
                connection
            })
            .collect()
    }

    /// Removes every connection, joined or not, and gives them.
    pub(super) fn take_connections(&mut self) -> Vec<Connection> {
        let taken = std::mem::take(&mut self.connections);
        for (&id, connection) in &taken {
            self.connection_left(id, connection);
        }
        taken.into_values().collect()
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
        self.push_to_viewers(|_, _| Some(vec![message.clone()]))
    }

    /// Pushes a step of the program's output to every remote viewer that is shown it: the whole
    /// output to the responder, the output without terminal queries to every other viewer. Gives
    /// those whose queue overflowed.
    pub(super) fn broadcast_output(&mut self, output: &Filtered) -> Vec<ViewerId> {
        let responder = self.responder();
        self.push_to_viewers(|id, viewer| {
            if viewer.noticed {
                return None;
            }
            let bytes = output_through(&mut viewer.edge, share(output, responder == Some(id)));
            Some(
                bytes
                    .chunks(MAX_PAYLOAD)
                    .map(|piece| Message::Output(piece.to_vec()))
                    .collect(),
            )
        })
    }

    /// Pushes to every remote viewer the messages `messages` gives for it, and gives those whose
    /// queue overflowed. A viewer whose queue overflowed is given nothing more.
    fn push_to_viewers(
        &mut self,
        messages: impl Fn(ViewerId, &mut RemoteViewer) -> Option<Vec<Message>>,
    ) -> Vec<ViewerId> {
        let mut overflowed = Vec::new();
        let mut gone = Vec::new();
        for (&id, connection) in &mut self.connections {
            let Some(viewer) = &mut connection.viewer else {
                continue;
            };
            for message in messages(id, viewer).into_iter().flatten() {
                match connection.queue.push(message) {
                    Pushed::Queued => continue,
                    Pushed::Overflowed => overflowed.push(id),
                    Pushed::Closed => gone.push(id),
                }
                break;
            }
        }
        for id in gone {
            self.remove(id);
        }
        overflowed
    }

    /// Queues for viewer `id`, in one step, what brings it to the session's current state: the
    /// session `size`, `screen`, and whether it is the responder, in that order. `resync` puts
    /// `Resync` in front, for a viewer that has been shown the program's output before; a viewer
    /// whose queue overflowed is always caught up like this. A viewer that cannot take it all is
    /// let go.
    pub(super) fn catch_up(&mut self, id: ViewerId, resync: bool, size: Size, screen: Screen<'_>) {
        let bytes = match self.remote_desktop_mut(id) {
            Some(viewer) => screen_through(&mut viewer.edge, screen.bytes()),
            None => Cow::Borrowed(screen.bytes()),
        };
        let screen = match screen {
            Screen::Snapshot(_) => snapshot_messages(&bytes),
            Screen::Notice(_) => vec![Message::Output(bytes.into_owned())],
        };
        let responder = Message::Responder {
            responder: self.responder() == Some(id),
        };
        let messages = resync
            .then_some(Message::Resync)
            .into_iter()
            .chain([Message::Size(size)])
            .chain(screen)
            .chain([responder])
            .collect();
        self.queue_replacing(id, messages);
    }

    /// Queues `messages` for connection `id` together, in place of what is queued if there is no
    /// room for both. A connection that cannot take them is removed.
    fn queue_replacing(&mut self, id: ViewerId, messages: Vec<Message>) {
        let Some(connection) = self.connections.get(&id) else {
            return;
        };
        if connection.queue.push_replacing(messages) != Pushed::Queued {
            self.remove(id);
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

    /// Notes that connection `id` is gone, and tells the size owner. A connection that never joined
    /// was no viewer and cannot own the size.
    fn connection_left(&mut self, id: ViewerId, connection: &Connection) {
        if let Some(kind) = connection.kind() {
            self.owners_left.extend(self.owner.left(id, kind));
            self.left.push(id);
        }
    }
}

/// What a viewer is sent of a step of the program's output: all of it for the responder, the rest
/// without terminal queries.
pub(super) fn share(output: &Filtered, responder: bool) -> &[u8] {
    if responder {
        &output.all
    } else {
        &output.without_queries
    }
}

/// `output` as the terminal behind `edge` is written it: as it is where there is no tag edge.
fn output_through<'a>(edge: &mut Option<TagEdge>, output: &'a [u8]) -> Cow<'a, [u8]> {
    match edge {
        Some(edge) => Cow::Owned(edge.output(output)),
        None => Cow::Borrowed(output),
    }
}

/// `screen`, which the session host drew itself, as the terminal behind `edge` is written it: as it
/// is where there is no tag edge.
fn screen_through<'a>(edge: &mut Option<TagEdge>, screen: &'a [u8]) -> Cow<'a, [u8]> {
    match edge {
        Some(edge) => Cow::Owned(edge.screen(screen)),
        None => Cow::Borrowed(screen),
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

    use tokio::time::{Instant, timeout};

    use super::*;
    use crate::host::sizing::{GONE_OWNER_WAIT, GoneOwnerReview, OwnerReason};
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
        viewers.connect(queue.clone(), tokio::spawn(async {}), None)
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

    /// A step of output holding a device attributes query.
    fn with_query() -> Filtered {
        Filtered {
            all: b"a\x1b[cb".to_vec(),
            without_queries: b"ab".to_vec(),
            device_attributes: 1,
        }
    }

    fn output(bytes: &[u8]) -> Message {
        Message::Output(bytes.to_vec())
    }

    #[tokio::test]
    async fn only_the_responder_is_sent_the_queries_as_the_responder_changes() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let (desktop, browser) = (ViewerQueue::new(), ViewerQueue::new());
        let desktop_id = connect(&mut viewers, &desktop);
        let browser_id = connect(&mut viewers, &browser);
        viewers.join(desktop_id, ViewerKind::Desktop);
        viewers.join(browser_id, ViewerKind::Browser);

        assert_eq!(viewers.responder(), Some(LAUNCHING));
        assert_eq!(viewers.broadcast_output(&with_query()), []);
        let _ = viewers.owner_mut().take(
            browser_id,
            ViewerKind::Browser,
            None,
            OwnerReason::PageAsked,
        );
        assert_eq!(viewers.broadcast_output(&with_query()), []);
        let _ = viewers
            .owner_mut()
            .take(desktop_id, ViewerKind::Desktop, None, OwnerReason::Typed);
        assert_eq!(viewers.broadcast_output(&with_query()), []);

        assert_eq!(
            drain(&desktop).await,
            [output(b"ab"), output(b"ab"), output(b"a\x1b[cb")]
        );
        assert_eq!(
            drain(&browser).await,
            [output(b"ab"), output(b"a\x1b[cb"), output(b"ab")]
        );
    }

    #[tokio::test]
    async fn the_launching_terminal_is_queued_the_queries_only_as_the_responder() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let desktop_id = connect(&mut viewers, &ViewerQueue::new());
        viewers.join(desktop_id, ViewerKind::Desktop);

        viewers.queue_output_for_launching(&with_query());
        let _ = viewers
            .owner_mut()
            .take(desktop_id, ViewerKind::Desktop, None, OwnerReason::Typed);
        viewers.queue_output_for_launching(&with_query());

        let (_, waiting) = viewers.take_launching().unwrap();
        assert_eq!(waiting, b"a\x1b[cbab");
    }

    #[tokio::test]
    async fn bytes_waiting_for_the_launching_terminal_are_written_before_the_output() {
        use std::io::Read;

        let (pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        viewers.queue_for_launching(b"notice");

        let room = timeout(SOON, viewers.waiting_room().unwrap())
            .await
            .unwrap()
            .unwrap();
        viewers.write_launching(room, b"output");

        assert!(viewers.waiting_room().is_none());
        let mut master = std::fs::File::from(pty.master().try_clone_to_owned().unwrap());
        let mut written = vec![0; b"noticeoutput".len()];
        master.read_exact(&mut written).unwrap();
        assert_eq!(written, b"noticeoutput");
    }

    #[tokio::test]
    async fn a_viewer_shown_the_notice_is_sent_no_output() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Desktop);

        viewers.start_notice(id, b"reset".to_vec());
        viewers.start_notice(LAUNCHING, b"reset".to_vec());
        assert_eq!(viewers.broadcast_output(&with_query()), []);
        viewers.queue_output_for_launching(&with_query());

        assert!(viewers.noticed(id));
        assert!(viewers.noticed(LAUNCHING));
        assert!(viewers.output_room().is_none());
        assert_eq!(drain(&queue).await, []);
        assert_eq!(viewers.take_launching().unwrap().1, b"");
    }

    #[tokio::test]
    async fn a_viewer_is_shown_the_notice_and_caught_up_in_its_own_way() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Desktop);

        for viewer in [LAUNCHING, id] {
            viewers.start_notice(viewer, b"[reset]".to_vec());
            viewers.show_notice(viewer, b"[notice]".to_vec());
            viewers.end_notice(viewer, b"[screen]");
        }
        assert_eq!(viewers.broadcast_output(&with_query()), []);
        viewers.queue_output_for_launching(&with_query());

        assert!(!viewers.noticed(LAUNCHING));
        assert!(!viewers.noticed(id));
        assert_eq!(
            viewers.take_launching().unwrap().1,
            b"[notice][reset][screen]a\x1b[cb"
        );
        assert_eq!(
            drain(&queue).await,
            [
                output(b"[notice]"),
                Message::Resync,
                Message::Snapshot(b"[screen]".to_vec()),
                output(b"ab"),
            ]
        );
    }

    #[tokio::test]
    async fn a_browser_viewer_is_never_noticed() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let id = connect(&mut viewers, &ViewerQueue::new());
        viewers.join(id, ViewerKind::Browser);

        viewers.start_notice(id, Vec::new());

        assert!(!viewers.noticed(id));
    }

    #[tokio::test]
    async fn the_owner_is_forgotten_however_it_goes() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let ids: Vec<ViewerId> = (0..3)
            .map(|_| {
                let id = connect(&mut viewers, &ViewerQueue::new());
                viewers.join(id, ViewerKind::Desktop);
                id
            })
            .collect();

        let left = |id| Handover {
            from: Some(id),
            to: None,
            reason: OwnerReason::OwnerLeft,
        };

        assert!(viewers.let_go_launching().is_some());
        assert_eq!(viewers.responder(), None);
        assert_eq!(viewers.take_owners_left(), [left(LAUNCHING)]);
        let _ = viewers
            .owner_mut()
            .take(ids[0], ViewerKind::Desktop, None, OwnerReason::Typed);
        viewers.remove(ids[0]);
        assert_eq!(viewers.responder(), None);
        assert_eq!(viewers.take_owners_left(), [left(ids[0])]);
        let _ = viewers
            .owner_mut()
            .take(ids[1], ViewerKind::Desktop, None, OwnerReason::Typed);
        viewers.let_go(ids[1], None);
        assert_eq!(viewers.responder(), None);
        assert_eq!(viewers.take_owners_left(), [left(ids[1])]);
        let _ = viewers
            .owner_mut()
            .take(ids[2], ViewerKind::Desktop, None, OwnerReason::Typed);
        drop(viewers.take_desktop_connections());
        assert_eq!(viewers.responder(), None);
        assert!(!viewers.has_desktop_viewer());
        assert_eq!(viewers.take_owners_left(), [left(ids[2])]);
        assert_eq!(viewers.take_owners_left(), []);
    }

    #[tokio::test]
    async fn a_browser_owner_is_handed_over_after_the_wait_however_it_goes() {
        let goes: [fn(&mut Viewers, ViewerId, &ViewerQueue); 4] = [
            |viewers, _, queue| {
                queue.discard();
                assert_eq!(viewers.broadcast(&Message::Size(SIZE)), []);
            },
            |viewers, id, _| viewers.remove(id),
            |viewers, id, _| viewers.let_go(id, None),
            |viewers, _, _| drop(viewers.take_connections()),
        ];
        for (index, go) in goes.into_iter().enumerate() {
            let (_pty, link) = link();
            let mut viewers = Viewers::new(link, SIZE);
            let queue = ViewerQueue::new();
            let id = connect(&mut viewers, &queue);
            viewers.join(id, ViewerKind::Browser);
            let _ = viewers
                .owner_mut()
                .take(id, ViewerKind::Browser, None, OwnerReason::PageAsked);
            let now = Instant::now();

            go(&mut viewers, id, &queue);

            assert_eq!(viewers.kind(id), None, "{index}");
            assert_eq!(viewers.responder(), None, "{index}");
            assert_eq!(
                viewers.take_owners_left(),
                [Handover {
                    from: Some(id),
                    to: None,
                    reason: OwnerReason::OwnerLeft
                }],
                "{index}"
            );
            let desktop = viewers.desktop_viewers();
            assert_eq!(
                viewers.owner_mut().review_gone_owner(now, &desktop),
                GoneOwnerReview::WakeAt(now + GONE_OWNER_WAIT),
                "{index}"
            );
        }
    }

    #[tokio::test]
    async fn a_desktop_owner_whose_queue_is_closed_is_handed_nothing_over() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Desktop);
        let _ = viewers
            .owner_mut()
            .take(id, ViewerKind::Desktop, None, OwnerReason::Typed);
        queue.discard();

        assert_eq!(viewers.broadcast(&Message::Size(SIZE)), []);

        assert_eq!(viewers.responder(), None);
        let desktop = viewers.desktop_viewers();
        assert_eq!(
            viewers
                .owner_mut()
                .review_gone_owner(Instant::now(), &desktop),
            GoneOwnerReview::Nothing
        );
    }

    #[tokio::test]
    async fn the_desktop_viewers_are_the_launching_terminal_and_joined_desktop_connections() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let desktop = connect(&mut viewers, &ViewerQueue::new());
        let browser = connect(&mut viewers, &ViewerQueue::new());
        let _waiting = connect(&mut viewers, &ViewerQueue::new());
        viewers.join(desktop, ViewerKind::Desktop);
        viewers.join(browser, ViewerKind::Browser);

        assert_eq!(viewers.desktop_viewers(), [LAUNCHING, desktop]);
        assert_eq!(viewers.kind(LAUNCHING), Some(ViewerKind::Desktop));
        drop(viewers.take_launching());
        viewers.remove(desktop);
        assert_eq!(viewers.desktop_viewers(), []);
        assert!(!viewers.has_desktop_viewer());
        assert_eq!(viewers.kind(LAUNCHING), None);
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
        viewers.catch_up(slow_id, true, SIZE, Screen::Snapshot(b"screen"));

        assert_eq!(
            drain(&slow).await,
            [
                Message::Resync,
                Message::Size(SIZE),
                Message::Snapshot(b"screen".to_vec()),
                Message::Responder { responder: false },
            ]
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

        viewers.catch_up(id, true, SIZE, Screen::Snapshot(b"screen"));

        assert_eq!(viewers.info().len(), 1);
        assert_eq!(viewers.send(id, Message::Resync), Delivery::Gone);
    }

    #[tokio::test]
    async fn a_joining_viewer_is_caught_up_with_the_size_the_screen_and_whether_it_responds() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Browser);

        viewers.catch_up(id, false, SIZE, Screen::Snapshot(b"screen"));

        assert_eq!(
            drain(&queue).await,
            [
                Message::Size(SIZE),
                Message::Snapshot(b"screen".to_vec()),
                Message::Responder { responder: false },
            ]
        );
    }

    #[tokio::test]
    async fn a_viewer_whose_size_change_was_dropped_with_its_queue_is_told_the_size_again() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::with_budget(200);
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Browser);
        let resized = Size {
            cols: 100,
            rows: 30,
        };

        assert_eq!(viewers.broadcast(&Message::Size(resized)), []);
        let overflowed = viewers.broadcast_output(&Filtered {
            all: vec![b'x'; 150],
            without_queries: vec![b'x'; 150],
            device_attributes: 0,
        });
        assert_eq!(overflowed, [id]);
        viewers.catch_up(id, true, resized, Screen::Snapshot(b"screen"));

        assert_eq!(
            drain(&queue).await,
            [
                Message::Resync,
                Message::Size(resized),
                Message::Snapshot(b"screen".to_vec()),
                Message::Responder { responder: false },
            ]
        );
    }

    #[tokio::test]
    async fn a_viewer_handed_the_responder_role_is_told_it_after_its_queue_overflowed() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::with_budget(200);
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Browser);

        let _ = viewers
            .owner_mut()
            .take(id, ViewerKind::Browser, None, OwnerReason::PageAsked);
        assert_eq!(
            viewers.send(id, Message::Responder { responder: true }),
            Delivery::Queued
        );
        let overflowed = viewers.broadcast(&Message::Output(vec![b'x'; 150]));
        assert_eq!(overflowed, [id]);
        viewers.catch_up(id, true, SIZE, Screen::Snapshot(b"screen"));

        assert_eq!(
            drain(&queue).await,
            [
                Message::Resync,
                Message::Size(SIZE),
                Message::Snapshot(b"screen".to_vec()),
                Message::Responder { responder: true },
            ]
        );
    }

    #[tokio::test]
    async fn a_noticed_viewer_is_caught_up_with_the_notice_in_place_of_the_screen() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Desktop);

        viewers.catch_up(id, true, SIZE, Screen::Notice(b"[notice]"));

        assert_eq!(
            drain(&queue).await,
            [
                Message::Resync,
                Message::Size(SIZE),
                output(b"[notice]"),
                Message::Responder { responder: false },
            ]
        );
    }

    #[tokio::test]
    async fn a_notice_that_overflows_the_queue_is_reported_for_a_resynchronisation() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::with_budget(100);
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Desktop);

        assert_eq!(viewers.show_notice(id, vec![b'n'; 90]), Delivery::Queued);
        assert_eq!(
            viewers.show_notice(id, vec![b'n'; 90]),
            Delivery::Overflowed
        );
        assert_eq!(
            viewers.show_notice(LAUNCHING, b"n".to_vec()),
            Delivery::Queued
        );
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
    async fn a_snapshot_larger_than_the_largest_payload_arrives_in_order_after_the_resync() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::new();
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Browser);
        let snapshot: Vec<u8> = (0..=u8::MAX).cycle().take(2 * MAX_PAYLOAD + 5).collect();

        viewers.catch_up(id, true, SIZE, Screen::Snapshot(&snapshot));

        let messages = drain(&queue).await;
        assert_eq!(messages[..2], [Message::Resync, Message::Size(SIZE)]);
        assert_eq!(messages[5], Message::Responder { responder: false });
        let pieces: Vec<&[u8]> = messages[2..5]
            .iter()
            .map(|message| match message {
                Message::Snapshot(bytes) => bytes.as_slice(),
                other => panic!("not a snapshot: {other:?}"),
            })
            .collect();
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces.concat(), snapshot);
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
    async fn the_last_message_of_a_closing_connection_is_delivered_however_full_its_queue_was() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::with_budget(100);
        connect(&mut viewers, &queue);
        assert_eq!(queue.push(Message::Output(vec![b'x'; 90])), Pushed::Queued);

        let writers: Vec<JoinHandle<()>> = viewers
            .take_connections()
            .into_iter()
            .map(|connection| connection.close_after(Some(Message::Exit { exit_code: 3 })))
            .collect();

        assert_eq!(writers.len(), 1);
        assert_eq!(drain(&queue).await, [Message::Exit { exit_code: 3 }]);
    }

    #[tokio::test]
    async fn a_desktop_viewer_with_a_full_queue_is_still_told_it_was_let_go() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::with_budget(100);
        let id = connect(&mut viewers, &queue);
        viewers.join(id, ViewerKind::Desktop);
        assert_eq!(queue.push(Message::Output(vec![b'x'; 90])), Pushed::Queued);

        let detached = Message::Detached { desktop_viewers: 2 };
        for connection in viewers.take_desktop_connections() {
            drop(connection.close_after(Some(detached.clone())));
        }

        assert_eq!(drain(&queue).await, [detached]);
    }

    #[tokio::test]
    async fn letting_go_of_a_connection_with_a_full_queue_still_delivers_its_last_message() {
        let (_pty, link) = link();
        let mut viewers = Viewers::new(link, SIZE);
        let queue = ViewerQueue::with_budget(100);
        let id = connect(&mut viewers, &queue);
        assert_eq!(queue.push(Message::Output(vec![b'x'; 90])), Pushed::Queued);

        viewers.let_go(id, Some(Message::Exit { exit_code: 0 }));

        assert_eq!(drain(&queue).await, [Message::Exit { exit_code: 0 }]);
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
