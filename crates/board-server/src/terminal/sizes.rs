//! The arbiters of the terminal sizes, each shared by the relays of one session's pages.
//!
//! What an arbiter says is done under its lock, so that no page is told an older fact after a newer
//! one, whichever relay it comes from.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use board_session_host::socket_dir::SessionName;
use tokio::sync::Notify;
use tokio::time::Instant;

use super::frames::ServerFrame;
use super::outbox::SizeAsk;
use super::queue::PageQueue;
use super::size_arbiter::{Effect, HostFrame, RelayId, SizeArbiter, SizeWish};

/// The arbiters of all sessions with a page.
#[derive(Debug, Default)]
pub(crate) struct SizeArbiters {
    sessions: Mutex<HashMap<SessionName, Weak<Mutex<Session>>>>,
}

impl SizeArbiters {
    /// The part of the page connection `number` in the size of session host `name`. Its page is
    /// told through `queue`, and answered within `answer_limit`.
    pub(super) fn page(
        &self,
        name: &SessionName,
        number: RelayId,
        queue: PageQueue,
        answer_limit: Duration,
    ) -> PageSize {
        let session = self.session(name);
        let limit_changed = Arc::new(Notify::new());
        let page = PagePart {
            queue,
            host: None,
            limit_changed: Arc::clone(&limit_changed),
        };
        {
            let mut session = locked(&session);
            session.arbiter.add(number, answer_limit);
            session.pages.insert(number, page);
        }
        PageSize {
            session,
            number,
            limit_changed,
        }
    }

    fn session(&self, name: &SessionName) -> Arc<Mutex<Session>> {
        let mut sessions = locked(&self.sessions);
        sessions.retain(|_, session| session.strong_count() > 0);
        if let Some(session) = sessions.get(name).and_then(Weak::upgrade) {
            return session;
        }
        let session = Arc::default();
        sessions.insert(name.clone(), Arc::downgrade(&session));
        session
    }
}

/// Where a connection to the session host takes size requests.
pub(super) trait SizeAsks: std::fmt::Debug + Send + Sync {
    /// Writes `ask` behind everything that waits, instead of a size request that waits.
    fn ask(&self, ask: SizeAsk);
    /// Drops what [`ask`](Self::ask) was given and is not written yet.
    fn withdraw(&self);
}

#[derive(Debug, Default)]
struct Session {
    arbiter: SizeArbiter,
    pages: BTreeMap<RelayId, PagePart>,
}

#[derive(Debug)]
struct PagePart {
    queue: PageQueue,
    /// The connection to the session host, while there is one.
    host: Option<Arc<dyn SizeAsks>>,
    /// Told when the limit is another one than before.
    limit_changed: Arc<Notify>,
}

impl Session {
    /// Gives an event of page connection `number` to the arbiter and does what it says.
    fn handle(&mut self, number: RelayId, event: impl FnOnce(&mut SizeArbiter) -> Vec<Effect>) {
        let before = self.arbiter.limit(number);
        let effects = event(&mut self.arbiter);
        let own = self.pages.get(&number);
        let host = own.and_then(|page| page.host.as_ref());
        for effect in effects {
            match effect {
                Effect::Ask(ask) => {
                    if let Some(host) = host {
                        host.ask(ask);
                    }
                }
                Effect::Withdraw => {
                    if let Some(host) = host {
                        host.withdraw();
                    }
                }
                Effect::Tell { relay, fact } => {
                    if let Some(page) = self.pages.get(&relay) {
                        page.queue.push_in_any_case(ServerFrame::SizeFact(fact));
                    }
                }
            }
        }
        if let Some(own) = own
            && self.arbiter.limit(number) != before
        {
            own.limit_changed.notify_one();
        }
    }
}

/// The part of one page connection in the size of its session. The arbiter forgets the connection
/// when this is dropped.
#[derive(Debug)]
pub(super) struct PageSize {
    session: Arc<Mutex<Session>>,
    number: RelayId,
    limit_changed: Arc<Notify>,
}

impl PageSize {
    pub(super) fn asked(&self, wish: SizeWish) {
        self.handle(|arbiter, number| arbiter.asked(number, wish, Instant::now()));
    }

    pub(super) fn page_gone(&self) {
        self.handle(|arbiter, number| {
            arbiter.page_gone(number);
            Vec::new()
        });
    }

    /// The size request whose confirmation has the number `confirmation` was written to the
    /// session host.
    pub(super) fn written(&self, confirmation: u64) {
        self.handle(|arbiter, number| arbiter.written(number, confirmation, Instant::now()));
    }

    /// The arbiter forgets the page connection.
    pub(super) fn close(&self) {
        let mut session = locked(&self.session);
        session.handle(self.number, |arbiter| arbiter.remove(self.number));
        session.pages.remove(&self.number);
    }

    /// Waits until a request of the page is without an answer for too long, and answers it with
    /// what is known. Cancelling the wait loses nothing.
    pub(super) async fn answer_at_the_limit(&self) {
        loop {
            let limit = locked(&self.session).arbiter.limit(self.number);
            let Some(limit) = limit else {
                self.limit_changed.notified().await;
                continue;
            };
            tokio::select! {
                () = tokio::time::sleep_until(limit) => break,
                () = self.limit_changed.notified() => {}
            }
        }
        self.handle(|arbiter, number| {
            let now = Instant::now();
            // It may have been answered in the meantime.
            if arbiter.limit(number).is_some_and(|limit| limit <= now) {
                arbiter.limit_reached(number, now)
            } else {
                Vec::new()
            }
        });
    }

    /// The page connection has joined at the session host, which takes size requests at `host`.
    /// `shell` says whether its program is a shell.
    pub(super) fn joined(self: &Arc<Self>, shell: bool, host: Arc<dyn SizeAsks>) -> HostSize {
        let mut session = locked(&self.session);
        if let Some(page) = session.pages.get_mut(&self.number) {
            page.host = Some(host);
        }
        session.handle(self.number, |arbiter| {
            arbiter.received(self.number, HostFrame::Info { shell }, Instant::now())
        });
        drop(session);
        HostSize {
            page: Arc::clone(self),
        }
    }

    fn handle(&self, event: impl FnOnce(&mut SizeArbiter, RelayId) -> Vec<Effect>) {
        locked(&self.session).handle(self.number, |arbiter| event(arbiter, self.number));
    }
}

impl Drop for PageSize {
    fn drop(&mut self) {
        self.close();
    }
}

/// What the arbiter learns from one connection to the session host. The connection counts as ended
/// when this is dropped.
#[derive(Debug)]
pub(super) struct HostSize {
    page: Arc<PageSize>,
}

impl HostSize {
    /// Takes `frame` in and has it shown to the page with `show`. A page hears whether it is the
    /// responder only after the fact about it, as that ends a catch-up; it is shown anything else
    /// before what follows from it.
    pub(super) fn received<T>(&self, frame: HostFrame, show: impl FnOnce() -> T) -> T {
        let number = self.page.number;
        let mut session = locked(&self.page.session);
        let mut take_in = || {
            session.handle(number, |arbiter| {
                arbiter.received(number, frame, Instant::now())
            });
        };
        if matches!(frame, HostFrame::Responder(_)) {
            take_in();
            show()
        } else {
            let shown = show();
            take_in();
            shown
        }
    }

    /// The session host replied to the request to confirm that has this number.
    pub(super) fn confirmed(&self, number: u64) {
        self.received(HostFrame::Handled(number), || {});
    }
}

impl Drop for HostSize {
    fn drop(&mut self) {
        let mut session = locked(&self.page.session);
        session.handle(self.page.number, |arbiter| arbiter.left(self.page.number));
        if let Some(page) = session.pages.get_mut(&self.page.number) {
            page.host = None;
        }
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // What the locks guard is consistent between its updates, so a panicking holder leaves nothing
    // to repair.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
