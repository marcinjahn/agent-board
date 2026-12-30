//! What becomes of the session size once the page that owned it gave it up or left while a desktop
//! viewer is attached, with the clock paused.

use futures_util::FutureExt;
use tempfile::TempDir;

use super::*;
use crate::recording::{RecordedKind, Recording};

const PAGE: Size = Size { cols: 46, rows: 30 };
const DESKTOP: Size = Size { cols: 90, rows: 30 };
const FOCUS_IN: &[u8] = b"\x1b[I";
const KEY: &[u8] = b"k";

/// How a page stops owning the size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
    GivesUp,
    Leaves,
}

/// A session with a desktop viewer, whose page took the size and then went as `goes` says. It is
/// recorded from the time the page had the size.
struct Scene {
    stage: Stage<'static>,
    goes: Goes,
    desktop: ViewerId,
    desktop_queue: ViewerQueue,
    page_queue: ViewerQueue,
    recording: TempDir,
}

impl Scene {
    async fn new(desktop_size: Size, page_size: Size, goes: Goes) -> Self {
        let mut stage = stage_without_terminal();
        let (desktop_queue, page_queue) = (ViewerQueue::new(), ViewerQueue::new());
        let desktop = stage
            .connect_with(Served::DesktopViewer, desktop_queue.clone())
            .await;
        stage
            .request(Request::ViewerSize {
                id: desktop,
                size: desktop_size,
            })
            .await;
        let page = stage.connect_with(Served::Server, page_queue.clone()).await;
        stage.request(Request::Join { id: page }).await;
        stage
            .request(Request::TakeSize {
                id: page,
                size: page_size,
            })
            .await;
        assert_eq!(stage.info().size_owner, Some(page.0));
        sent(&desktop_queue);
        sent(&page_queue);

        let recording = tempfile::tempdir().unwrap();
        stage.session.recorder =
            Some(Recorder::create(&recording.path().join("rec"), page_size).unwrap());
        let mut scene = Self {
            stage,
            goes,
            desktop,
            desktop_queue,
            page_queue,
            recording,
        };
        scene
            .handle(match goes {
                Goes::GivesUp => Request::ReleaseSize { id: page },
                Goes::Leaves => Request::Closed { id: page },
            })
            .await;
        scene
    }

    /// Runs the session on `request` and for 10 seconds after it.
    async fn handle(&mut self, request: Request) {
        assert!(self.stage.requests.send(request).await.is_ok());
        let session = &mut self.stage.session;
        let run = async {
            while session.step().await.is_none() {
                session.record_owners_left();
                session.note_viewers_left();
            }
        };
        assert!(
            timeout(Duration::from_secs(10), run).await.is_err(),
            "the session ended"
        );
    }

    async fn type_at_desktop(&mut self, bytes: &[u8]) {
        self.handle(Request::Input {
            id: self.desktop,
            bytes: bytes.to_vec(),
        })
        .await;
    }

    /// The sizes the desktop viewer and the page were told since the last call.
    fn sizes_told(&self) -> [Vec<Size>; 2] {
        [&self.desktop_queue, &self.page_queue].map(|queue| {
            sent(queue)
                .into_iter()
                .filter_map(|message| match message {
                    Message::Size(size) => Some(size),
                    _ => None,
                })
                .collect()
        })
    }

    /// The sizes the desktop viewer and the page are told when the session takes `size` once.
    fn told_once(&self, size: Size) -> [Vec<Size>; 2] {
        let page = match self.goes {
            Goes::GivesUp => vec![size],
            Goes::Leaves => Vec::new(),
        };
        [vec![size], page]
    }

    /// What was recorded since the page had the size.
    fn recorded(&self) -> Vec<RecordedKind> {
        Recording::open(&self.recording.path().join("rec"))
            .unwrap()
            .into_events()
            .into_iter()
            .map(|event| event.kind)
            .skip_while(|kind| matches!(kind, RecordedKind::Start(_)))
            .collect()
    }

    /// The record of the page no longer owning the size.
    fn page_went(&self) -> RecordedKind {
        RecordedKind::Owner {
            viewer: None,
            reason: match self.goes {
                Goes::GivesUp => OwnerReason::GaveUp,
                Goes::Leaves => OwnerReason::OwnerLeft,
            },
        }
    }

    /// The record of the desktop viewer coming to own the size.
    fn desktop_owns(&self, reason: OwnerReason) -> RecordedKind {
        RecordedKind::Owner {
            viewer: Some((self.desktop.0, ViewerKind::Desktop)),
            reason,
        }
    }

    /// The size of the program's terminal.
    fn program_size(&self) -> Size {
        let size = rustix::termios::tcgetwinsize(&self.stage.program_terminal).unwrap();
        Size {
            cols: size.ws_col,
            rows: size.ws_row,
        }
    }

    /// Gives the program's terminal a size of its own, which shows whether the session sets one
    /// afterwards.
    fn mark_program_size(&self, size: Size) {
        let size = rustix::termios::Winsize {
            ws_row: size.rows,
            ws_col: size.cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        rustix::termios::tcsetwinsize(&self.stage.program_terminal, size).unwrap();
    }
}

/// Everything put in `queue` since the last call.
fn sent(queue: &ViewerQueue) -> Vec<Message> {
    std::iter::from_fn(|| queue.pop().now_or_never().flatten()).collect()
}

#[tokio::test(start_paused = true)]
async fn a_page_that_gives_the_size_up_or_leaves_changes_no_size_beside_a_desktop_viewer() {
    for goes in [Goes::GivesUp, Goes::Leaves] {
        let scene = Scene::new(DESKTOP, PAGE, goes).await;

        assert_eq!(scene.program_size(), PAGE, "{goes:?}");
        assert_eq!(sent(&scene.desktop_queue), [], "{goes:?}");
        let page_told = match goes {
            Goes::GivesUp => vec![Message::Responder { responder: false }],
            Goes::Leaves => Vec::new(),
        };
        assert_eq!(sent(&scene.page_queue), page_told, "{goes:?}");
        assert_eq!(scene.recorded(), [scene.page_went()], "{goes:?}");
        let info = scene.stage.info();
        assert_eq!((info.size_owner, info.size), (None, PAGE), "{goes:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn using_the_desktop_viewer_after_the_page_went_changes_the_size_to_its_own_once() {
    const MARK: Size = Size { cols: 33, rows: 11 };

    for goes in [Goes::GivesUp, Goes::Leaves] {
        for (input, reason) in [
            (FOCUS_IN, OwnerReason::FocusReport),
            (KEY, OwnerReason::Typed),
        ] {
            let context = format!("{goes:?}, {reason:?}");
            let mut scene = Scene::new(DESKTOP, PAGE, goes).await;

            scene.type_at_desktop(input).await;

            let changes = [
                scene.page_went(),
                scene.desktop_owns(reason),
                RecordedKind::Size(DESKTOP),
            ];
            assert_eq!(scene.program_size(), DESKTOP, "{context}");
            assert_eq!(scene.sizes_told(), scene.told_once(DESKTOP), "{context}");
            assert_eq!(scene.recorded(), changes, "{context}");
            assert_eq!(scene.stage.written(), input, "{context}");

            scene.mark_program_size(MARK);
            scene.type_at_desktop(input).await;

            assert_eq!(scene.program_size(), MARK, "{context}");
            assert_eq!(scene.sizes_told(), [vec![], vec![]], "{context}");
            assert_eq!(scene.recorded(), changes, "{context}");
            assert_eq!(scene.stage.written(), input, "{context}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_first_key_at_a_desktop_viewer_shown_the_notice_only_changes_the_size() {
    const SMALL: Size = Size { cols: 80, rows: 24 };
    const WIDE_PAGE: Size = Size {
        cols: 100,
        rows: 30,
    };

    for goes in [Goes::GivesUp, Goes::Leaves] {
        let mut scene = Scene::new(SMALL, WIDE_PAGE, goes).await;
        assert!(scene.stage.session.viewers.noticed(scene.desktop));

        scene.type_at_desktop(KEY).await;

        let changes = [
            scene.page_went(),
            scene.desktop_owns(OwnerReason::Typed),
            RecordedKind::Size(SMALL),
        ];
        assert_eq!(scene.program_size(), SMALL, "{goes:?}");
        assert_eq!(scene.sizes_told(), scene.told_once(SMALL), "{goes:?}");
        assert_eq!(scene.recorded(), changes, "{goes:?}");
        assert_eq!(scene.stage.written(), b"", "{goes:?}");

        scene.type_at_desktop(KEY).await;

        assert_eq!(scene.sizes_told(), [vec![], vec![]], "{goes:?}");
        assert_eq!(scene.recorded(), changes, "{goes:?}");
        assert_eq!(scene.stage.written(), KEY, "{goes:?}");
    }
}
