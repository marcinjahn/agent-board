//! Whose turn it is to write into a session's prompt.
//!
//! A page that attaches an image writes into the prompt in several steps, and typed delivery
//! writes a whole message by itself. Without an order between them the message would go out with
//! the half-attached image. So each delivery waits until no page holds the prompt, and a page's
//! hold waits until no delivery is under way. Several pages may hold one prompt at once.
//!
//! The turns order only what the board itself writes: they know nothing of the session's state
//! and of what is typed elsewhere. They belong to the session host, by its name, as the session
//! id behind it may change.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use board_session_host::socket_dir::SessionName;
use tokio::sync::Notify;
use tokio::time::Instant;

/// How long a page's hold lasts unless the page renews it, so that a page that went to sleep
/// does not keep the deliveries back.
const HOLD_LIMIT: Duration = Duration::from_secs(120);

/// The turns at the prompts of all session hosts.
#[derive(Debug, Default)]
pub(crate) struct PromptTurns {
    prompts: Mutex<HashMap<SessionName, Weak<Prompt>>>,
}

impl PromptTurns {
    /// Waits until no page holds the prompt of session host `name` and no other delivery is under
    /// way there, and takes the turn until the returned guard is dropped.
    pub fn deliver(&self, name: &SessionName) -> impl Future<Output = DeliveryTurn> + use<> {
        let prompt = self.prompt(name);
        async move { prompt.deliver().await }
    }

    /// The holds of one page on the prompt of session host `name`.
    pub fn page(&self, name: &SessionName) -> PagePrompt {
        PagePrompt {
            prompt: self.prompt(name),
            hold: Mutex::new(None),
        }
    }

    fn prompt(&self, name: &SessionName) -> Arc<Prompt> {
        let mut prompts = locked(&self.prompts);
        prompts.retain(|_, prompt| prompt.strong_count() > 0);
        if let Some(prompt) = prompts.get(name).and_then(Weak::upgrade) {
            return prompt;
        }
        let prompt = Arc::new(Prompt::default());
        prompts.insert(name.clone(), Arc::downgrade(&prompt));
        prompt
    }
}

/// The prompt of one session host.
#[derive(Debug, Default)]
struct Prompt {
    turns: Mutex<Turns>,
    /// Told whenever a turn was given back.
    given_back: Notify,
}

#[derive(Debug, Default)]
struct Turns {
    delivering: bool,
    /// When each page's hold ends by itself.
    holds: HashMap<u64, Instant>,
    next_hold: u64,
}

impl Prompt {
    async fn deliver(self: &Arc<Self>) -> DeliveryTurn {
        loop {
            // Listening from before the look, so that a turn given back right after it counts.
            let given_back = self.given_back.notified();
            tokio::pin!(given_back);
            given_back.as_mut().enable();
            let held_until = {
                let mut turns = locked(&self.turns);
                let now = Instant::now();
                let held_until = turns.holds.values().copied().filter(|end| *end > now).max();
                if !turns.delivering && held_until.is_none() {
                    turns.delivering = true;
                    drop(turns);
                    return DeliveryTurn(Arc::clone(self));
                }
                held_until
            };
            match held_until {
                Some(end) => tokio::select! {
                    () = given_back => {}
                    () = tokio::time::sleep_until(end) => {}
                },
                None => given_back.await,
            }
        }
    }

    async fn hold(self: &Arc<Self>) -> PageHold {
        loop {
            let given_back = self.given_back.notified();
            tokio::pin!(given_back);
            given_back.as_mut().enable();
            {
                let mut turns = locked(&self.turns);
                if !turns.delivering {
                    let id = turns.next_hold;
                    turns.next_hold += 1;
                    turns.holds.insert(id, Instant::now() + HOLD_LIMIT);
                    drop(turns);
                    return PageHold {
                        prompt: Arc::clone(self),
                        id,
                    };
                }
            }
            given_back.await;
        }
    }
}

/// A delivery's turn at a prompt, until it is dropped.
#[derive(Debug)]
#[must_use = "dropping it gives the turn back"]
pub(crate) struct DeliveryTurn(Arc<Prompt>);

impl Drop for DeliveryTurn {
    fn drop(&mut self) {
        locked(&self.0.turns).delivering = false;
        self.0.given_back.notify_waiters();
    }
}

/// What one page holds of a prompt: nothing, or its turn. Dropping it ends the hold.
#[derive(Debug)]
pub(crate) struct PagePrompt {
    prompt: Arc<Prompt>,
    hold: Mutex<Option<PageHold>>,
}

impl PagePrompt {
    /// Holds the prompt for the page, once no delivery is under way. A prompt the page holds
    /// already is held anew, for the full time.
    pub async fn hold(&self) {
        let renewed = self.prompt.hold().await;
        let replaced = locked(&self.hold).replace(renewed);
        drop(replaced);
    }

    /// Ends the page's hold, if it has one.
    pub fn release(&self) {
        let released = locked(&self.hold).take();
        drop(released);
    }
}

#[derive(Debug)]
struct PageHold {
    prompt: Arc<Prompt>,
    id: u64,
}

impl Drop for PageHold {
    fn drop(&mut self) {
        locked(&self.prompt.turns).holds.remove(&self.id);
        self.prompt.given_back.notify_waiters();
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every update is a single step, so a panicking holder leaves nothing half-done.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use tokio::time::timeout;

    use super::*;

    const MOMENT: Duration = Duration::from_millis(10);

    fn name(name: &str) -> SessionName {
        name.parse().unwrap()
    }

    /// Whether a delivery to `host` gets its turn at once, which it then gives back.
    async fn may_deliver(turns: &PromptTurns, host: &str) -> bool {
        timeout(MOMENT, turns.deliver(&name(host))).await.is_ok()
    }

    #[tokio::test(start_paused = true)]
    async fn a_delivery_waits_until_the_page_releases_the_prompt() {
        let turns = PromptTurns::default();
        let page = turns.page(&name("api"));
        page.hold().await;
        assert!(!may_deliver(&turns, "api").await);

        let mut delivery = std::pin::pin!(turns.deliver(&name("api")));
        assert!(timeout(MOMENT, &mut delivery).await.is_err());
        page.release();

        assert!(timeout(MOMENT, delivery).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_waits_until_the_delivery_is_over() {
        let turns = PromptTurns::default();
        let delivery = turns.deliver(&name("api")).await;
        let page = turns.page(&name("api"));

        let mut hold = std::pin::pin!(page.hold());
        assert!(timeout(MOMENT, &mut hold).await.is_err());
        drop(delivery);

        assert!(timeout(MOMENT, hold).await.is_ok());
        assert!(!may_deliver(&turns, "api").await);
    }

    #[tokio::test(start_paused = true)]
    async fn deliveries_to_one_prompt_take_turns() {
        let turns = PromptTurns::default();
        let first = turns.deliver(&name("api")).await;
        assert!(!may_deliver(&turns, "api").await);

        drop(first);

        assert!(may_deliver(&turns, "api").await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_delivery_waits_for_every_page_that_holds() {
        let turns = PromptTurns::default();
        let (first, second) = (turns.page(&name("api")), turns.page(&name("api")));
        first.hold().await;
        assert!(timeout(MOMENT, second.hold()).await.is_ok());

        first.release();
        assert!(!may_deliver(&turns, "api").await);
        second.release();

        assert!(may_deliver(&turns, "api").await);
    }

    #[tokio::test(start_paused = true)]
    async fn prompts_of_other_session_hosts_are_free() {
        let turns = PromptTurns::default();
        let page = turns.page(&name("api"));
        page.hold().await;

        assert!(may_deliver(&turns, "web").await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_goes_away_ends_its_hold() {
        let turns = PromptTurns::default();
        let page = turns.page(&name("api"));
        page.hold().await;

        drop(page);

        assert!(may_deliver(&turns, "api").await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_ends_by_itself_after_its_limit() {
        let turns = PromptTurns::default();
        let page = turns.page(&name("api"));
        page.hold().await;
        let held_at = Instant::now();

        let _delivery = turns.deliver(&name("api")).await;

        let waited = held_at.elapsed();
        assert!(waited >= HOLD_LIMIT && waited < HOLD_LIMIT + MOMENT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_taken_again_lasts_its_full_time_from_then() {
        let turns = PromptTurns::default();
        let page = turns.page(&name("api"));
        page.hold().await;
        tokio::time::advance(HOLD_LIMIT / 2).await;
        page.hold().await;
        let renewed_at = Instant::now();

        let _delivery = turns.deliver(&name("api")).await;

        let waited = renewed_at.elapsed();
        assert!(waited >= HOLD_LIMIT && waited < HOLD_LIMIT + MOMENT);
    }

    #[tokio::test(start_paused = true)]
    async fn one_release_ends_a_hold_that_was_taken_twice() {
        let turns = PromptTurns::default();
        let page = turns.page(&name("api"));
        page.hold().await;
        page.hold().await;

        page.release();

        assert!(may_deliver(&turns, "api").await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_that_ran_out_is_taken_again_only_after_the_delivery() {
        let turns = PromptTurns::default();
        let page = turns.page(&name("api"));
        page.hold().await;
        let delivery = turns.deliver(&name("api")).await;

        assert!(timeout(MOMENT, page.hold()).await.is_err());
        drop(delivery);

        assert!(timeout(MOMENT, page.hold()).await.is_ok());
        assert!(!may_deliver(&turns, "api").await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_that_is_given_up_leaves_the_turn_free() {
        let turns = PromptTurns::default();
        let delivery = turns.deliver(&name("api")).await;
        let page = turns.page(&name("api"));
        assert!(timeout(MOMENT, page.hold()).await.is_err());
        assert!(!may_deliver(&turns, "api").await);

        drop(delivery);

        assert!(may_deliver(&turns, "api").await);
    }

    #[tokio::test]
    async fn a_prompt_nobody_uses_is_forgotten() {
        let turns = PromptTurns::default();
        drop(turns.page(&name("api")));

        let _web = turns.page(&name("web"));

        assert_eq!(locked(&turns.prompts).len(), 1);
    }
}
