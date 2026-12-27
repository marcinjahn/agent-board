//! The session host against the sessions that the model of the terminal's size recorded in
//! `web/tests/fixtures/terminal-size-sessions.json`: given the same, it tells the same viewers the
//! same.

use std::collections::HashMap;

use futures_util::FutureExt;
use serde::Deserialize;

use super::*;
use crate::host::sizing::GONE_OWNER_WAIT;

const SESSIONS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/tests/fixtures/terminal-size-sessions.json"
));

/// The number the recording has for the terminal that launched the session.
const FIRST: u64 = 1;

#[derive(Deserialize)]
struct Recorded {
    name: String,
    shell: bool,
    host: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    #[serde(flatten)]
    event: Event,
    tells: Vec<Told>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
enum Event {
    Handles { viewer: u64, request: Asked },
    Resent { viewer: u64 },
    Lost { viewer: u64 },
    Waited,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Asked {
    Open { kind: Kind },
    Join,
    Take(Size),
    Release,
    Input,
    Confirm,
    ViewerSize(Size),
    Close,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Browser,
    Desktop,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Told {
    viewer: u64,
    frame: Frame,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Frame {
    Info {
        shell: bool,
    },
    Resync,
    Size(Size),
    Snapshot,
    Responder {
        is: bool,
    },
    Handled,
    /// The end of the connection, which no queue holds.
    Closed,
}

struct Viewer {
    id: ViewerId,
    kind: Kind,
    queue: ViewerQueue,
}

struct Replay<'fd> {
    stage: Stage<'fd>,
    launching: Option<&'fd Terminal>,
    viewers: HashMap<u64, Viewer>,
}

impl Replay<'_> {
    async fn play(&mut self, event: &Event) {
        match event {
            Event::Handles { viewer, request } => self.handle(*viewer, request).await,
            Event::Resent { viewer } => {
                let id = self.viewers[viewer].id;
                self.stage.session.resynchronise(id);
            }
            Event::Lost { viewer } => self.close(*viewer).await,
            Event::Waited => self.wait_for_the_gone_owner(),
        }
        let session = &mut self.stage.session;
        session.record_owners_left();
        session.note_viewers_left();
        session.review_gone_owner().unwrap();
    }

    async fn handle(&mut self, viewer: u64, request: &Asked) {
        if let Asked::Open { kind } = request {
            return self.open(viewer, *kind).await;
        }
        if let Asked::Close = request {
            return self.close(viewer).await;
        }
        if viewer == FIRST && self.launching.is_some() {
            return self.handle_launching(request).await;
        }
        let id = self.viewers[&viewer].id;
        let request = match request {
            Asked::Join => Request::Join { id },
            Asked::Take(size) => Request::TakeSize { id, size: *size },
            Asked::Release => Request::ReleaseSize { id },
            Asked::Input => Request::Input {
                id,
                bytes: b"x".to_vec(),
            },
            Asked::Confirm => Request::ConfirmHandled { id },
            Asked::ViewerSize(size) => Request::ViewerSize { id, size: *size },
            Asked::Open { .. } | Asked::Close => unreachable!(),
        };
        self.stage.request(request).await;
    }

    async fn handle_launching(&mut self, request: &Asked) {
        let session = &mut self.stage.session;
        match request {
            Asked::Input => session
                .on_terminal_event(TerminalEvent::Input(b"x".to_vec()))
                .await
                .unwrap(),
            Asked::ViewerSize(size) => {
                let terminal = self.launching.unwrap();
                rustix::termios::tcsetwinsize(&terminal.slave, winsize(*size)).unwrap();
                session.on_window_change().unwrap();
            }
            other => panic!("the launching terminal does not send {other:?}"),
        }
    }

    async fn open(&mut self, viewer: u64, kind: Kind) {
        let queue = ViewerQueue::new();
        let (reply, id) = oneshot::channel();
        let opening = Opening {
            role: match kind {
                Kind::Browser => Served::Server,
                Kind::Desktop => Served::DesktopViewer,
            },
            peer_pid: None,
            queue: queue.clone(),
            writer: tokio::spawn(async {}),
            reply,
        };
        self.stage.request(Request::Open(opening)).await;
        let id = id.await.unwrap();
        self.viewers.insert(viewer, Viewer { id, kind, queue });
    }

    async fn close(&mut self, viewer: u64) {
        if let Some(Viewer { id, .. }) = self.viewers.remove(&viewer) {
            self.stage.request(Request::Closed { id }).await;
        } else if viewer == FIRST && self.launching.is_some() {
            let session = &mut self.stage.session;
            session
                .on_terminal_event(TerminalEvent::Gone)
                .await
                .unwrap();
        }
    }

    fn wait_for_the_gone_owner(&mut self) {
        let session = &mut self.stage.session;
        let desktops = session.viewers.desktop_viewers();
        let after = Instant::now() + GONE_OWNER_WAIT;
        let owner = session.viewers.owner_mut();
        match owner.review_gone_owner(after, &desktops) {
            GoneOwnerReview::Nothing => {}
            GoneOwnerReview::HandTo(id) => session
                .take_size_at_desktop_viewer(id, OwnerReason::HandedOver)
                .unwrap(),
            GoneOwnerReview::WakeAt(due) => panic!("the wait lasts until {due:?}"),
        }
    }

    /// What was queued since the last call, by the numbers of the viewers.
    fn told(&self) -> Vec<Told> {
        let mut told = Vec::new();
        for (&viewer, Viewer { queue, .. }) in &self.viewers {
            while let Some(message) = queue.pop().now_or_never().flatten() {
                let frame = match message {
                    Message::SessionInfo(info) => Frame::Info {
                        shell: info.kind == SessionKind::Shell,
                    },
                    Message::Resync => Frame::Resync,
                    Message::Size(size) => Frame::Size(size),
                    Message::Snapshot(_) => Frame::Snapshot,
                    Message::Responder { responder } => Frame::Responder { is: responder },
                    Message::Handled => Frame::Handled,
                    Message::Output(_) => continue,
                    other => panic!("viewer {viewer} is told {other:?}"),
                };
                told.push(Told { viewer, frame });
            }
        }
        self.comparable(told)
    }

    /// In the order of the viewers, as each has a connection of its own. What a desktop terminal
    /// is shown, such as the notice, is not the model's.
    fn comparable(&self, mut told: Vec<Told>) -> Vec<Told> {
        told.retain(|Told { viewer, frame }| match self.viewers.get(viewer) {
            None => false,
            Some(Viewer { kind, .. }) => {
                *kind == Kind::Browser || matches!(frame, Frame::Size(_) | Frame::Responder { .. })
            }
        });
        told.sort_by_key(|told| told.viewer);
        told
    }
}

fn winsize(size: Size) -> rustix::termios::Winsize {
    rustix::termios::Winsize {
        ws_row: size.rows,
        ws_col: size.cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

#[tokio::test]
async fn the_session_host_tells_its_viewers_what_the_model_of_the_size_says() {
    let sessions: Vec<Recorded> = serde_json::from_str(SESSIONS).unwrap();
    let mut played = 0;
    for Recorded { name, shell, host } in &sessions {
        let launching = (!shell).then(Terminal::open);
        let stage = match &launching {
            Some(launching) => stage(launching, true),
            None => shell_stage(),
        };
        let mut replay = Replay {
            stage,
            launching: launching.as_ref(),
            viewers: HashMap::new(),
        };
        for (at, Entry { event, tells }) in host.iter().enumerate() {
            replay.play(event).await;
            let told = replay.told();
            let recorded = replay.comparable(tells.clone());
            assert_eq!(told, recorded, "{name}, entry {at}: {event:?}");
            played += 1;
        }
    }
    assert!(played > 0, "no session is recorded");
}
