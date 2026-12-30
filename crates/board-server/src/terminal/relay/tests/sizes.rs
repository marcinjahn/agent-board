//! What pages are told about the size of the terminal, by real relays between stand-in pages and a
//! stand-in session host.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::*;
use crate::terminal::frames::Want;
use crate::terminal::recorded_sizes::{
    self, Asked, Done, Event, Frame, PassedOn, Recorded, Request, What,
};

const BIG: Size = Size {
    cols: 120,
    rows: 40,
};
const BIGGER: Size = Size {
    cols: 200,
    rows: 60,
};

/// The pages of one session, each with its relay and the session host's end of its connection.
struct Company {
    _state: tempfile::TempDir,
    app: Arc<AppState>,
    runtime_dir: tempfile::TempDir,
    listener: UnixListener,
    settings: Settings,
    members: BTreeMap<u64, Member>,
}

struct Member {
    page: PageHandle,
    host: Option<UnixStream>,
    relay: JoinHandle<()>,
}

impl Company {
    /// Nobody yet, where no keepalive comes between what the pages are sent.
    fn new(settings: Settings) -> Self {
        let runtime_dir = tempfile::tempdir().unwrap();
        let directory = SocketDirectory::new(runtime_dir.path().to_owned());
        let listener = UnixListener::bind(directory.socket_path(&target().name)).unwrap();
        let (state, app) = app();
        Self {
            _state: state,
            app,
            runtime_dir,
            listener,
            settings: Settings {
                keepalive_interval: Duration::from_secs(3600),
                page_silence_limit: Duration::from_secs(3600),
                ..settings
            },
            members: BTreeMap::new(),
        }
    }

    /// A company of one page, caught up and without the size.
    async fn of_one(info: Message, settings: Settings) -> Self {
        let mut company = Self::new(settings);
        company.join(1, info).await;
        company.catch_up(1, false).await;
        company
    }

    /// Has page connection `number` come, whose session host says nothing yet.
    fn come(&mut self, number: u64) {
        let (page, page_handle) = StandInPage::new(2 * OUTBOX_LIMIT_COUNT);
        let (connection, host) = connection();
        let target = Target {
            directory: SocketDirectory::new(self.runtime_dir.path().to_owned()),
            ..target()
        };
        let relay = spawn_relay(
            Arc::clone(&self.app),
            target,
            self.settings,
            page,
            connection,
        );
        let member = Member {
            page: page_handle,
            host: Some(host),
            relay,
        };
        assert!(self.members.insert(number, member).is_none());
        assert_eq!(
            self.members.len() as u64,
            number,
            "the numbers are in order"
        );
    }

    /// Joins page connection `number`, again if it lost its connection to the session host.
    async fn join(&mut self, number: u64, info: Message) {
        match self.members.get(&number) {
            None => self.come(number),
            Some(member) if member.host.is_none() => self.is_found_again(number).await,
            Some(_) => {}
        }
        self.tell(number, info).await;
        assert_eq!(self.asked(number).await, Message::Join);
        assert_eq!(self.shown(number).await, frame(ServerFrame::Reset));
    }

    /// The relay of page connection `number`, which lost its connection, opens another one.
    async fn is_found_again(&mut self, number: u64) {
        let (mut host, _) = timeout(SOON, self.listener.accept())
            .await
            .expect("the session is joined again")
            .unwrap();
        protocol::accept(&mut host, &Hello::new(Role::SessionHost))
            .await
            .unwrap();
        self.member(number).host = Some(host);
    }

    /// Ends a catch-up at [`SIZE`] and returns the fact that came with it.
    async fn catch_up(&mut self, number: u64, responder: bool) -> SizeFact {
        self.tell(number, Message::Size(SIZE)).await;
        self.tell(number, Message::Responder { responder }).await;
        assert_eq!(self.shown(number).await, frame(size_frame(SIZE)));
        let fact = self.fact(number).await;
        assert_eq!(
            self.shown(number).await,
            frame(ServerFrame::Responder { responder })
        );
        fact
    }

    fn member(&mut self, number: u64) -> &mut Member {
        self.members.get_mut(&number).unwrap()
    }

    fn host(&mut self, number: u64) -> &mut UnixStream {
        self.member(number).host.as_mut().unwrap()
    }

    /// The session host tells the relay of page connection `number` something.
    async fn tell(&mut self, number: u64, message: Message) {
        send(self.host(number), message).await;
    }

    /// The session host does what makes page connection `number` the owner at `size`.
    async fn grant(&mut self, number: u64, size: Size) {
        self.tell(number, Message::Responder { responder: true })
            .await;
        self.tell(number, Message::Size(size)).await;
    }

    /// The next thing the session host is asked for on the connection of `number`.
    async fn asked(&mut self, number: u64) -> Message {
        received(self.host(number)).await.unwrap()
    }

    async fn assert_asked(&mut self, number: u64, messages: &[Message]) {
        for message in messages {
            assert_eq!(self.asked(number).await, *message);
        }
    }

    async fn assert_nothing_asked(&mut self, number: u64) {
        assert_nothing_received(self.host(number)).await;
    }

    async fn page_sends(&mut self, number: u64, frame: ws::Message) {
        self.member(number).page.send(frame).await;
    }

    /// Has page `number` send more input than its connection to the session host holds.
    async fn page_fills(&mut self, number: u64) -> Vec<Vec<u8>> {
        let filler = filler();
        send_input(&self.member(number).page, &filler).await;
        self.page_is_read(number).await;
        filler
    }

    async fn page_is_read(&mut self, number: u64) {
        let page = &self.member(number).page;
        let reading = async {
            while page.unread() > 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        timeout(SOON, reading).await.expect("the page is read");
    }

    /// Has page `number` send `frame` and the relay read it at the present time of a [`Clock`]. A
    /// timer would not end while that stands still, and would move it afterwards, so this counts
    /// the turns it gives the relay instead.
    async fn page_sends_and_is_read(&mut self, number: u64, frame: ws::Message) {
        const TURNS: usize = 100;
        self.page_sends(number, frame).await;
        let page = &self.member(number).page;
        for _ in 0..TURNS {
            if page.unread() == 0 {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("the relay did not read the request of page {number} in {TURNS} turns");
    }

    /// The next frame page `number` is sent.
    async fn shown(&mut self, number: u64) -> ws::Message {
        self.member(number).page.take().await.unwrap()
    }

    /// The next fact page `number` is told, past everything else.
    async fn fact(&mut self, number: u64) -> SizeFact {
        loop {
            if let ws::Message::Text(text) = self.shown(number).await
                && let Ok(ServerText::SizeFact(fact)) = serde_json::from_str(&text)
            {
                return fact;
            }
        }
    }

    /// The first fact that answers request `seq` of page `number`.
    async fn answer(&mut self, number: u64, seq: u64) -> SizeFact {
        loop {
            let fact = self.fact(number).await;
            if fact.answered == seq {
                return fact;
            }
        }
    }

    /// The connection of `number` to the session host is lost.
    fn lose(&mut self, number: u64) {
        self.member(number).host = None;
    }

    async fn page_goes(&mut self, number: u64) {
        let page = &self.member(number).page;
        page.send(ws::Message::Close(None)).await;
        page.gone().await;
    }

    /// The connection of page `number` breaks off right after the page sent `frames`: its relay
    /// learns of both at once.
    async fn page_breaks_off_after(&mut self, number: u64, frames: Vec<ws::Message>) {
        self.member(number).page.break_off();
        for frame in frames {
            self.page_sends(number, frame).await;
        }
        self.tell(number, Message::Output(b"x".to_vec())).await;
        self.page_goes(number).await;
    }

    /// The session host ends the connection of a page that went, and with it the relay.
    async fn end(&mut self, number: u64) {
        assert_eq!(received(self.host(number)).await, None);
        self.lose(number);
        timeout(SOON, &mut self.member(number).relay)
            .await
            .unwrap()
            .unwrap();
    }

    /// The server stops, which its pages are told and nothing else.
    async fn stop(mut self) {
        self.app.shutdown.cancel();
        let numbers: Vec<u64> = self.members.keys().copied().collect();
        for number in numbers {
            let last = self.member(number).page.take().await;
            assert!(
                matches!(last, Some(ws::Message::Close(_))),
                "page {number} was sent {last:?}"
            );
            assert_eq!(self.member(number).page.take().await, None);
            self.end(number).await;
        }
    }

    /// Nothing waits that a page was sent and the test did not take.
    fn assert_all_seen(&mut self, context: &str) {
        for (number, member) in &mut self.members {
            let sent = member.page.sent.try_recv();
            assert!(sent.is_err(), "before {context}, page {number}: {sent:?}");
        }
    }

    async fn assert_nothing_shown(&mut self, number: u64) {
        let shown = timeout(QUIET, self.member(number).page.sent.recv()).await;
        assert!(shown.is_err(), "page {number} was sent {shown:?}");
    }

    /// No page that is still there is sent anything, nor is the session host asked for anything.
    async fn assert_nothing_more(&mut self) {
        let there: Vec<u64> = self
            .members
            .iter()
            .filter(|(_, member)| member.host.is_some())
            .map(|(number, _)| *number)
            .collect();
        for number in there {
            self.assert_nothing_shown(number).await;
            self.assert_nothing_asked(number).await;
        }
    }
}

/// A text frame to the page, as far as these tests read it.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ServerText {
    SizeFact(SizeFact),
}

fn frame(frame: ServerFrame) -> ws::Message {
    ws::Message::Text(frame.text().into())
}

const fn size_frame(size: Size) -> ServerFrame {
    ServerFrame::Size {
        cols: size.cols,
        rows: size.rows,
    }
}

fn wants(want: &str, seq: u64, room: Size) -> ws::Message {
    let Size { cols, rows } = room;
    let frame = serde_json::json!({
        "type": "wantSize", "want": want, "seq": seq, "cols": cols, "rows": rows,
    });
    text(&frame.to_string())
}

/// The page's own request for the size, without saying what it wants.
fn fits(Size { cols, rows }: Size) -> ws::Message {
    let frame = serde_json::json!({"type": "fit", "cols": cols, "rows": rows});
    text(&frame.to_string())
}

const OWN_RELEASE: &str = r#"{"type":"release"}"#;

/// Who owns the size, which it is, and what the page's request came to.
const fn told(fact: SizeFact) -> (SizeOwner, Size, SizeOutcome) {
    let size = Size {
        cols: fact.cols,
        rows: fact.rows,
    };
    (fact.owner, size, fact.outcome)
}

fn shell_session_info() -> Message {
    let Message::SessionInfo(info) = session_info() else {
        unreachable!("the session information is one");
    };
    Message::SessionInfo(SessionInfo {
        kind: SessionKind::Shell,
        ..info
    })
}

/// Time that stands still but for [`Clock::reach`], so that a limit passes exactly where it did in
/// the recording.
struct Clock {
    start: Instant,
    /// Tokio moves a paused clock on by itself, unless a blocking task runs. This one ends when the
    /// sender is dropped, or by itself so that what waits in vain runs into its time limit.
    _held: std::sync::mpsc::Sender<()>,
}

impl Clock {
    const HELD: Duration = Duration::from_secs(5);

    fn hold() -> Self {
        let (held, released) = std::sync::mpsc::channel::<()>();
        let holding = tokio::task::spawn_blocking(move || released.recv_timeout(Self::HELD));
        // Wakes the runtime at the end, which sees only then that the clock may go on.
        tokio::spawn(holding);
        Self {
            start: Instant::now(),
            _held: held,
        }
    }

    /// How many milliseconds passed.
    fn now(&self) -> u128 {
        self.start.elapsed().as_millis()
    }

    async fn reach(&self, at: u64) {
        let until = self.start + Duration::from_millis(at);
        tokio::time::advance(until.saturating_duration_since(Instant::now())).await;
    }

    /// Lets the relays do all they can do at this time.
    async fn settle() {
        for _ in 0..3 {
            // The relays have their turn and the runtime looks at its sockets before this goes on.
            tokio::task::yield_now().await;
        }
    }
}

/// Relays between pages and a session host do what the simulated ones did.
#[test]
fn every_recorded_session_gets_what_the_simulated_relays_did() {
    let sessions = recorded_sizes::sessions();
    assert!(!sessions.is_empty());
    for session in sessions
        .iter()
        .filter(|session| !shows_a_take_before_its_writing(session))
    {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap()
            .block_on(replay(session));
    }
}

/// Whether a relay reads the size it asked for before its request is written, on a connection not
/// known to confirm anything. The page is then answered with the writing, and the relays here write
/// at once, so theirs would be answered earlier than the simulated one.
fn shows_a_take_before_its_writing(session: &Recorded) -> bool {
    let mut confirming = BTreeSet::new();
    let mut unwritten = BTreeMap::new();
    session.relays.iter().any(|entry| {
        let mut shows = false;
        match entry.event {
            Event::Read {
                relay,
                frame: Frame::Info { shell: false, .. },
                ..
            } => {
                confirming.remove(&relay);
            }
            Event::Read {
                relay,
                frame: Frame::Info { .. } | Frame::Handled { .. },
                ..
            } => {
                confirming.insert(relay);
            }
            Event::Read {
                relay,
                frame: Frame::Size(size),
                ..
            } => {
                shows = !confirming.contains(&relay) && unwritten.get(&relay) == Some(&size);
            }
            Event::Written { relay, .. } | Event::Left { relay, .. } => {
                unwritten.remove(&relay);
            }
            _ => {}
        }
        for done in &entry.does {
            if let What::Request(Request::Take { size, .. }) = done.what {
                unwritten.insert(done.relay, size);
            }
        }
        shows
    })
}

async fn replay(session: &Recorded) {
    let clock = Clock::hold();
    let company = || Company::new(Settings::default());
    let mut now = company();
    // The relays of the servers before this one.
    let mut before = 0;
    let mut joined = BTreeSet::new();
    let mut waiting = BTreeMap::new();
    for (index, entry) in session.relays.iter().enumerate() {
        let context = format!("{:?}, event {index}: {:?}", session.name, entry.event);
        let (Some(relay), Some(at)) = (entry.event.relay(), entry.event.at()) else {
            before += now.members.len() as u64;
            std::mem::replace(&mut now, company()).stop().await;
            joined.clear();
            waiting.clear();
            continue;
        };
        if clock.now() < at.into() {
            clock.reach(at - 1).await;
            Clock::settle().await;
            now.assert_all_seen(&context);
            clock.reach(at).await;
        }
        let number = relay - before;
        while (now.members.len() as u64) < number {
            now.come(now.members.len() as u64 + 1);
        }
        let (mut asked, mut shown) = expected(&entry.does, before);
        match &entry.event {
            Event::Read {
                frame: Frame::Info { shell, claims },
                ..
            } => {
                let info = if *shell {
                    shell_session_info()
                } else {
                    described(*claims)
                };
                now.join(number, info).await;
                joined.insert(number);
                asked.extend(waiting.remove(&number));
            }
            Event::Read { frame: read, .. } => {
                let (message, page_frame) = read.both_ways();
                now.tell(number, message).await;
                let own = shown.entry(number).or_default();
                let at = if matches!(read, Frame::Responder { .. }) {
                    own.len()
                } else {
                    0
                };
                own.splice(at..at, page_frame);
            }
            Event::Asked { asked, .. } => {
                now.page_sends_and_is_read(number, asked.frame()).await;
            }
            Event::PassedOn { message, .. } => {
                let (frame, message) = message.both_ways();
                now.page_sends_and_is_read(number, frame).await;
                if joined.contains(&number) {
                    asked.push(message);
                } else if !matches!(message, Message::Input(_)) {
                    // The latest request waits for a session host to take it, input is dropped.
                    waiting.insert(number, message);
                }
            }
            Event::Left { .. } => {
                now.lose(number);
                now.is_found_again(number).await;
                joined.remove(&number);
            }
            Event::PageGone { .. } => now.page_goes(number).await,
            Event::Closed { .. } if !now.member(number).page.frames.is_closed() => {
                // The relays of a server that stops all end at once.
                assert!(entry.does.is_empty(), "{context}");
            }
            Event::Closed { .. } => {
                now.end(number).await;
                shown.remove(&number);
            }
            // What is asked for is written at once here.
            Event::Written { .. } | Event::Limit { .. } => {}
            Event::Restarted => unreachable!("it is of no relay"),
        }
        for message in asked {
            assert_eq!(now.asked(number).await, message, "{context}");
        }
        for (page, frames) in shown {
            for frame in frames {
                assert_eq!(now.shown(page).await, frame, "{context}, page {page}");
            }
        }
        assert_eq!(clock.now(), at.into(), "{context}: it came late");
        Clock::settle().await;
    }
    drop(clock);
    now.assert_nothing_more().await;
}

/// What the session host is asked for, and what each page is told, where the first relay has the
/// number after `before`.
fn expected(does: &[Done], before: u64) -> (Vec<Message>, BTreeMap<u64, Vec<ws::Message>>) {
    let mut asked = Vec::new();
    let mut shown: BTreeMap<u64, Vec<ws::Message>> = BTreeMap::new();
    for done in does {
        match done.what {
            What::Request(request) => asked.push(request.message()),
            // What is asked for is written at once here, so nothing is left to withdraw.
            What::Withdraw(_) => {}
            What::Show(fact) => {
                let fact = frame(ServerFrame::SizeFact(fact));
                shown.entry(done.relay - before).or_default().push(fact);
            }
        }
    }
    (asked, shown)
}

impl Frame {
    /// What the session host sends and what the page gets for it, if anything.
    fn both_ways(self) -> (Message, Option<ws::Message>) {
        match self {
            Self::Info { .. } => unreachable!("a join is more than a frame"),
            Self::Resync => (Message::Resync, Some(frame(ServerFrame::Reset))),
            Self::Size(size) => (Message::Size(size), Some(frame(size_frame(size)))),
            Self::Snapshot => {
                let screen = b"screen".as_slice();
                let shown = ws::Message::Binary(Bytes::from_static(screen));
                (Message::Snapshot(screen.to_vec()), Some(shown))
            }
            Self::Responder { is: responder } => {
                let shown = frame(ServerFrame::Responder { responder });
                (Message::Responder { responder }, Some(shown))
            }
            Self::Handled { .. } => (Message::Handled, None),
        }
    }
}

impl Request {
    const fn message(self) -> Message {
        match self {
            Self::Take { size, .. } => Message::TakeSize(size),
            Self::Confirm { .. } => Message::ConfirmHandled,
        }
    }
}

impl Asked {
    fn frame(self) -> ws::Message {
        let want = match self.want {
            Want::Take => "take",
            Want::Keep => "keep",
            Want::Release => "release",
        };
        wants(want, self.seq, self.room)
    }
}

impl PassedOn {
    /// The page's frame and what the session host gets for it.
    fn both_ways(self) -> (ws::Message, Message) {
        match self {
            Self::Input => (input(b"x"), Message::Input(b"x".to_vec())),
            Self::Fit(size) => (fits(size), Message::TakeSize(size)),
            Self::Release => (text(OWN_RELEASE), Message::ReleaseSize),
        }
    }
}

/// The session host of a session that was started before it could confirm anything never answers a
/// request to do so; one of a time in between says that it does.
#[tokio::test]
async fn each_request_is_answered_in_time_by_a_session_host_that_never_confirms() {
    for info in [session_info(), confirming_session_info()] {
        let limit = Duration::from_millis(300);
        let settings = Settings {
            size_answer_limit: limit,
            ..Settings::default()
        };
        let mut company = Company::of_one(info, settings).await;

        let mut asked = Instant::now();
        for (seq, room) in [(1, BIG), (2, BIGGER)] {
            company.page_sends(1, wants("take", seq, room)).await;
            let answer = company.answer(1, seq).await;
            assert_eq!(told(answer), (SizeOwner::None, SIZE, SizeOutcome::NotYet));
            let waited = asked.elapsed();
            assert!(
                waited >= limit && waited < limit + MARGIN,
                "answered after {waited:?}"
            );
            asked = Instant::now();
        }
        company
            .assert_asked(
                1,
                &[
                    Message::ConfirmHandled,
                    Message::TakeSize(BIG),
                    Message::ConfirmHandled,
                    Message::TakeSize(BIGGER),
                    Message::ConfirmHandled,
                ],
            )
            .await;

        company.grant(1, BIGGER).await;
        assert_eq!(
            told(company.fact(1).await),
            (SizeOwner::You, SIZE, SizeOutcome::NotYet)
        );
        assert_eq!(
            told(company.fact(1).await),
            (SizeOwner::You, BIGGER, SizeOutcome::Applied)
        );
    }
}

#[tokio::test]
async fn a_prompt_release_and_progress_marks_between_size_requests_get_the_replies_meant_for_them()
{
    let settings = Settings {
        mark_interval: 1,
        ..Settings::default()
    };
    let mut company = Company::of_one(confirming_session_info(), settings).await;
    company.page_sends(1, text(HOLD)).await;
    company.page_sends(1, wants("take", 1, BIG)).await;
    company.page_sends(1, input(b"x")).await;
    company.page_sends(1, text(RELEASE)).await;
    company.page_sends(1, wants("take", 2, BIGGER)).await;
    company
        .assert_asked(
            1,
            &[
                Message::ConfirmHandled,
                Message::TakeSize(BIG),
                Message::ConfirmHandled,
                Message::Input(b"x".to_vec()),
                Message::ConfirmHandled,
                Message::ConfirmHandled,
            ],
        )
        .await;

    company.tell(1, Message::Handled).await;
    company.grant(1, BIG).await;
    assert_eq!(company.fact(1).await.answered, 0);
    company.assert_nothing_asked(1).await;

    company.tell(1, Message::Handled).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIGGER), Message::ConfirmHandled])
        .await;
    company.tell(1, Message::Size(BIGGER)).await;
    // The mark's reply ends neither the hold nor the size request.
    company.tell(1, Message::Handled).await;
    assert!(!may_deliver(&company.app, QUIET).await);
    company.tell(1, Message::Handled).await;
    assert!(may_deliver(&company.app, SOON).await);
    assert_eq!(company.fact(1).await.answered, 0);
    company.assert_nothing_shown(1).await;

    company.tell(1, Message::Handled).await;
    assert_eq!(
        told(company.answer(1, 2).await),
        (SizeOwner::You, BIGGER, SizeOutcome::Applied)
    );
}

#[tokio::test]
async fn wishes_behind_a_session_host_that_does_not_read_are_reduced_to_the_first_and_the_latest() {
    let mut company = Company::of_one(shell_session_info(), Settings::default()).await;
    let filler = company.page_fills(1).await;
    for frame in [
        wants("take", 1, BIG),
        input(b"x"),
        wants("take", 2, SIZE),
        wants("take", 3, BIGGER),
        input(b"y"),
    ] {
        company.page_sends(1, frame).await;
    }
    company.page_is_read(1).await;

    read_filler(company.host(1), filler).await;
    company
        .assert_asked(
            1,
            &[
                Message::TakeSize(BIG),
                Message::ConfirmHandled,
                Message::Input(b"x".to_vec()),
                Message::Input(b"y".to_vec()),
            ],
        )
        .await;
    company.grant(1, BIG).await;
    company.tell(1, Message::Handled).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIGGER), Message::ConfirmHandled])
        .await;
    company.tell(1, Message::Size(BIGGER)).await;
    company.tell(1, Message::Handled).await;
    assert_eq!(
        told(company.answer(1, 3).await),
        (SizeOwner::You, BIGGER, SizeOutcome::Applied)
    );
}

#[tokio::test]
async fn a_page_that_gives_the_size_up_is_answered_and_the_session_host_is_asked_for_nothing() {
    for (owns, answer) in [
        (false, (SizeOwner::None, SIZE, SizeOutcome::Applied)),
        (true, (SizeOwner::You, SIZE, SizeOutcome::Refused)),
    ] {
        let mut company = Company::new(Settings::default());
        company.join(1, shell_session_info()).await;
        company.catch_up(1, owns).await;

        company.page_sends(1, wants("release", 1, BIG)).await;

        assert_eq!(told(company.answer(1, 1).await), answer);
        company.assert_nothing_asked(1).await;
    }
}

#[tokio::test]
async fn giving_the_size_up_behind_a_take_under_way_is_answered_once_that_is_done() {
    let mut company = Company::of_one(shell_session_info(), Settings::default()).await;
    company.page_sends(1, wants("take", 1, BIG)).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
        .await;

    company.page_sends(1, wants("release", 2, BIG)).await;
    company.assert_nothing_shown(1).await;
    company.grant(1, BIG).await;
    assert_eq!(company.fact(1).await.answered, 0);
    company.assert_nothing_shown(1).await;
    company.tell(1, Message::Handled).await;

    assert_eq!(
        told(company.answer(1, 2).await),
        (SizeOwner::You, BIG, SizeOutcome::Refused)
    );
    company.assert_nothing_asked(1).await;
}

#[tokio::test]
async fn a_waiting_size_request_of_a_gone_page_is_not_written() {
    for (owns, want) in [(false, "take"), (true, "take"), (true, "release")] {
        let mut company = Company::new(Settings::default());
        company.join(1, shell_session_info()).await;
        company.catch_up(1, owns).await;
        let filler = company.page_fills(1).await;
        company.page_sends(1, wants(want, 1, BIG)).await;
        company.page_sends(1, input(b"last")).await;
        company.page_goes(1).await;

        read_filler(company.host(1), filler).await;
        assert_eq!(company.asked(1).await, Message::Input(b"last".to_vec()));
        company.end(1).await;
    }
}

#[tokio::test]
async fn nothing_is_asked_for_after_a_take_under_way_when_its_page_goes() {
    for gives_up in [false, true] {
        let mut company = Company::of_one(shell_session_info(), Settings::default()).await;
        company.page_sends(1, wants("take", 1, BIG)).await;
        company
            .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
            .await;
        if gives_up {
            company.page_sends(1, wants("release", 2, BIG)).await;
            company.page_is_read(1).await;
        }

        company.page_goes(1).await;

        company.end(1).await;
    }
}

#[tokio::test]
async fn nothing_is_asked_for_after_a_take_under_way_when_writing_to_its_page_fails() {
    let mut company = Company::of_one(shell_session_info(), Settings::default()).await;
    company.page_sends(1, wants("take", 1, BIG)).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
        .await;

    let gives_up = vec![wants("release", 2, BIG)];
    company.page_breaks_off_after(1, gives_up).await;

    company.end(1).await;
}

#[tokio::test]
async fn a_size_request_read_after_a_failed_write_is_not_written() {
    for (owns, want) in [(false, "take"), (true, "release")] {
        let mut company = Company::new(Settings::default());
        company.join(1, shell_session_info()).await;
        company.catch_up(1, owns).await;
        let filler = company.page_fills(1).await;
        let sent = vec![wants(want, 1, BIG), input(b"last")];
        company.page_breaks_off_after(1, sent).await;

        read_filler(company.host(1), filler).await;
        assert_eq!(company.asked(1).await, Message::Input(b"last".to_vec()));
        company.end(1).await;
    }
}

#[tokio::test]
async fn a_wish_sent_while_joining_is_asked_for_once_the_page_is_caught_up() {
    let mut company = Company::new(Settings::default());
    company.come(1);
    company.page_sends(1, wants("take", 1, SIZE)).await;
    company.page_sends(1, input(b"dropped")).await;
    company.page_sends(1, wants("take", 2, BIG)).await;
    company.page_is_read(1).await;

    company.join(1, shell_session_info()).await;
    company.assert_nothing_asked(1).await;
    company.catch_up(1, false).await;

    company
        .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
        .await;
    company.grant(1, BIG).await;
    company.tell(1, Message::Handled).await;
    assert_eq!(
        told(company.answer(1, 2).await),
        (SizeOwner::You, BIG, SizeOutcome::Applied)
    );
}

#[tokio::test]
async fn a_take_without_an_answer_is_asked_again_after_the_connection_was_lost() {
    for written in [false, true] {
        let mut company = Company::of_one(shell_session_info(), Settings::default()).await;
        if !written {
            company.page_fills(1).await;
        }
        company.page_sends(1, wants("take", 1, BIG)).await;
        company.page_is_read(1).await;
        if written {
            company
                .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
                .await;
        }

        company.lose(1);
        company.join(1, shell_session_info()).await;
        company.catch_up(1, false).await;

        company
            .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
            .await;
        company.grant(1, BIG).await;
        company.tell(1, Message::Handled).await;
        assert_eq!(
            told(company.answer(1, 1).await),
            (SizeOwner::You, BIG, SizeOutcome::Applied)
        );
    }
}

#[tokio::test]
async fn a_take_without_an_answer_is_asked_again_after_the_page_fell_behind() {
    let mut company = Company::of_one(shell_session_info(), tiny_queue()).await;
    company.page_sends(1, wants("take", 1, BIG)).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
        .await;

    company
        .tell(1, Message::Output(vec![b'x'; TINY_QUEUE + 1]))
        .await;
    assert_eq!(received(company.host(1)).await, None);
    company.lose(1);
    company.join(1, shell_session_info()).await;
    company.catch_up(1, false).await;

    company
        .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
        .await;
    company.grant(1, BIG).await;
    company.tell(1, Message::Handled).await;
    assert_eq!(
        told(company.answer(1, 1).await),
        (SizeOwner::You, BIG, SizeOutcome::Applied)
    );
}

#[tokio::test]
async fn late_input_of_the_old_connection_goes_before_the_wish_of_the_page_that_came_back() {
    let mut company = Company::of_one(session_info(), Settings::default()).await;
    let left = company.page_fills(1).await;
    company.page_goes(1).await;

    company.join(2, session_info()).await;
    company.catch_up(2, false).await;
    company.page_sends(2, wants("take", 1, BIG)).await;

    // Input takes the size for its connection, so the request comes after all of it.
    read_filler(company.host(1), left).await;
    company.assert_nothing_asked(2).await;
    company.end(1).await;
    company
        .assert_asked(
            2,
            &[
                Message::ConfirmHandled,
                Message::TakeSize(BIG),
                Message::ConfirmHandled,
            ],
        )
        .await;
}

#[tokio::test]
async fn what_an_old_page_left_to_do_changes_what_a_new_page_is_told() {
    let mut company = Company::new(Settings::default());
    company.join(1, shell_session_info()).await;
    company.catch_up(1, true).await;
    let left = company.page_fills(1).await;
    company.page_sends(1, text(OWN_RELEASE)).await;
    company.page_goes(1).await;

    company.join(2, shell_session_info()).await;
    let before = company.catch_up(2, false).await;
    assert_eq!(before.owner, SizeOwner::Page);

    read_filler(company.host(1), left).await;
    assert_eq!(company.asked(1).await, Message::ReleaseSize);
    company
        .tell(1, Message::Responder { responder: false })
        .await;
    let after = company.fact(2).await;
    assert_eq!(after.owner, SizeOwner::None);
    assert!(after.generation > before.generation);
    company.end(1).await;
}

#[tokio::test]
async fn a_page_that_said_what_it_wants_cannot_replace_that_by_requests_of_its_own() {
    let mut company = Company::of_one(shell_session_info(), Settings::default()).await;
    let filler = company.page_fills(1).await;
    for frame in [
        wants("take", 1, BIG),
        fits(BIGGER),
        text(OWN_RELEASE),
        input(b"x"),
    ] {
        company.page_sends(1, frame).await;
    }
    company.page_is_read(1).await;

    read_filler(company.host(1), filler).await;
    company
        .assert_asked(
            1,
            &[
                Message::TakeSize(BIG),
                Message::ConfirmHandled,
                Message::Input(b"x".to_vec()),
            ],
        )
        .await;
    company.grant(1, BIG).await;
    company.tell(1, Message::Handled).await;
    assert_eq!(
        told(company.answer(1, 1).await),
        (SizeOwner::You, BIG, SizeOutcome::Applied)
    );

    company.page_sends(1, wants("take", 2, BIGGER)).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIGGER), Message::ConfirmHandled])
        .await;
}

/// There is no time limit while its connection is open: only what it sends, or the end of the
/// connection, lets the next request through.
#[tokio::test]
async fn a_session_host_that_hangs_holds_later_requests_back_until_it_goes_on() {
    let limit = Duration::from_millis(300);
    let settings = Settings {
        size_answer_limit: limit,
        ..Settings::default()
    };
    let mut company = Company::of_one(shell_session_info(), settings).await;
    let asked = Instant::now();
    company.page_sends(1, wants("take", 1, BIG)).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
        .await;
    assert_eq!(
        told(company.answer(1, 1).await),
        (SizeOwner::None, SIZE, SizeOutcome::NotYet)
    );
    assert!(asked.elapsed() >= limit);

    company.page_sends(1, wants("take", 2, BIGGER)).await;
    assert_eq!(
        told(company.answer(1, 2).await),
        (SizeOwner::None, SIZE, SizeOutcome::NotYet)
    );
    company.assert_nothing_asked(1).await;

    company.grant(1, BIG).await;
    company.tell(1, Message::Handled).await;
    company
        .assert_asked(1, &[Message::TakeSize(BIGGER), Message::ConfirmHandled])
        .await;
}

#[tokio::test]
async fn the_next_request_reaches_the_connection_that_replaces_one_with_a_request_under_way() {
    for overflows in [false, true] {
        let mut company = Company::of_one(shell_session_info(), tiny_queue()).await;
        company.page_sends(1, wants("take", 1, BIG)).await;
        company
            .assert_asked(1, &[Message::TakeSize(BIG), Message::ConfirmHandled])
            .await;

        if overflows {
            company
                .tell(1, Message::Output(vec![b'x'; TINY_QUEUE + 1]))
                .await;
            assert_eq!(received(company.host(1)).await, None);
        }
        company.lose(1);
        company.join(1, shell_session_info()).await;
        company.page_sends(1, wants("take", 2, BIGGER)).await;
        company.page_is_read(1).await;
        company.catch_up(1, false).await;

        company
            .assert_asked(1, &[Message::TakeSize(BIGGER), Message::ConfirmHandled])
            .await;
        company.grant(1, BIGGER).await;
        company.tell(1, Message::Handled).await;
        assert_eq!(
            told(company.answer(1, 2).await),
            (SizeOwner::You, BIGGER, SizeOutcome::Applied)
        );
    }
}
