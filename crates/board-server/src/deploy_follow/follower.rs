//! The task that reads.

use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use board_core::delivery::Applied;
use board_core::deploy_follow::{DeployReadings, DueRead, Following, Outcome, Request};
use board_core::deploy_queue::DeployQueue;
use futures_util::{StreamExt, stream};
use jiff::{SignedDuration, Timestamp};
use tokio_util::sync::CancellationToken;

use super::reads::{Told, read};
use crate::deployment_waits;
use crate::error::{Error, chain};
use crate::github::{Cause, Github, GithubSettings, READS_AT_ONCE, Tag};
use crate::state::AppState;
use crate::typed_delivery;

/// The longest sleep between two looks at the clock, which goes on while the machine is suspended,
/// unlike a sleep.
const LONGEST_SLEEP: Duration = Duration::from_mins(1);

const SHORTEST_SLEEP: Duration = Duration::from_secs(1);

/// A read that was not made again for this long no longer counts as failing.
const FAILING_FOR: SignedDuration = SignedDuration::from_mins(10);

/// Follows the queue until the server stops, which also ends the `gh`s under way.
pub(crate) async fn follow_forever(
    app: Arc<AppState>,
    settings: GithubSettings,
    shutdown: CancellationToken,
) {
    let mut follower = Follower::new(app, settings);
    tokio::select! {
        () = shutdown.cancelled() => {}
        () = follower.follow() => {}
    }
}

struct Follower {
    app: Arc<AppState>,
    github: Github,
    readings: DeployReadings,
    /// What the file says.
    saved: DeployReadings,
    is_saving_failing: bool,
    /// The tag of the last answer to each read. Never saved: only beside the answer it came with
    /// does "nothing changed" say anything.
    tags: Vec<(Request, Tag)>,
    failing: Failing,
}

/// What the reads up to the next pause came to.
#[derive(Default)]
struct Tally {
    calls: usize,
    unchanged: usize,
}

impl Follower {
    fn new(app: Arc<AppState>, settings: GithubSettings) -> Self {
        let readings = DeployReadings::clone(&app.deploy_follow.readings());
        Self {
            github: Github::new(settings, Arc::clone(&app.github_turns)),
            app,
            saved: readings.clone(),
            readings,
            is_saving_failing: false,
            tags: Vec::new(),
            failing: Failing::default(),
        }
    }

    async fn follow(&mut self) {
        loop {
            let next = self.catch_up().await.unwrap_or_else(|error| {
                tracing::error!("following the deploy queue failed:\n{}", chain(&error));
                Some(Timestamp::MAX)
            });
            let woken = Arc::clone(&self.app);
            tokio::select! {
                () = woken.deploy_follow.woken.notified() => {}
                () = self.sleep_until(next) => {}
            }
        }
    }

    /// Reads what is due until nothing is, and tells when something is again.
    async fn catch_up(&mut self) -> Result<Option<Timestamp>, Error> {
        let mut tally = Tally::default();
        loop {
            let (queue, waited) = self
                .app
                .with_lock(|locked| {
                    let waited = deployment_waits::followed(locked)?;
                    Ok((locked.deploy_queue().clone(), waited))
                })
                .await?;
            let following = Following {
                queue: &queue,
                waited: &waited,
            };
            let round = self.readings.begin_round(following, self.app.now());
            if round.reads.is_empty() {
                self.keep().await?;
                self.failing.forget_old(self.app.now());
                if round.next.is_none() {
                    self.tags.clear();
                }
                log(&tally, &queue);
                return Ok(round.next);
            }
            self.make(round.reads, &mut tally).await;
            self.readings.settle(following, self.app.now());
            self.keep().await?;
        }
    }

    async fn make(&mut self, due: Vec<DueRead>, tally: &mut Tally) {
        let due: Vec<(Request, Option<Tag>)> = due
            .into_iter()
            .map(|due| {
                let tag = self.take_tag(&due.request).filter(|_| due.is_known);
                (due.request, tag)
            })
            .collect();
        let (app, github) = (Arc::clone(&self.app), self.github.clone());
        let (app, github) = (&app, &github);
        let mut answers = stream::iter(due)
            .map(|(request, last)| async move {
                let told = read(github, &request, last.as_ref(), || app.now()).await;
                (request, last, told)
            })
            .buffer_unordered(READS_AT_ONCE);
        while let Some((request, last, told)) = answers.next().await {
            tally.calls += 1;
            self.take(request, last, told, tally);
        }
    }

    fn take(&mut self, request: Request, last: Option<Tag>, told: Told, tally: &mut Tally) {
        let now = self.app.now();
        let Told {
            outcome,
            count,
            tag,
            cause,
        } = told;
        let is_unchanged = matches!(outcome, Outcome::Unchanged);
        if is_unchanged {
            tally.unchanged += 1;
        }
        // A failed read leaves the answer from before, and its tag with it.
        let kept = if is_unchanged || cause.is_some() {
            last
        } else {
            tag
        };
        self.failing.note(&request, cause, now);
        self.readings.record(&request, outcome, count, now);
        if let Some(tag) = kept {
            self.tags.push((request, tag));
        }
    }

    fn take_tag(&mut self, request: &Request) -> Option<Tag> {
        let at = self.tags.iter().position(|(known, _)| known == request)?;
        Some(self.tags.swap_remove(at).1)
    }

    /// Serves the readings, and writes them when they say something new.
    async fn keep(&mut self) -> Result<(), Error> {
        if *self.app.deploy_follow.readings() == self.readings {
            return Ok(());
        }
        let readings = Arc::new(self.readings.clone());
        self.serve(Arc::clone(&readings)).await?;
        if readings.says_the_same_as(&self.saved) {
            return Ok(());
        }
        let app = Arc::clone(&self.app);
        let saving = Arc::clone(&readings);
        let saved =
            tokio::task::spawn_blocking(move || app.deploy_follow.kept.save(&saving)).await?;
        match saved {
            Ok(()) => {
                self.saved = DeployReadings::clone(&readings);
                self.is_saving_failing = false;
            }
            Err(error) => {
                if !self.is_saving_failing {
                    tracing::warn!("cannot keep the readings of the deployments: {error}");
                }
                self.is_saving_failing = true;
            }
        }
        Ok(())
    }

    /// Serves `readings`, lets the lines catch up with them under the same lock, so no answer sees
    /// one without the other, and types the hub what became due by them.
    async fn serve(&self, readings: Arc<DeployReadings>) -> Result<(), Error> {
        typed_delivery::start_for_hub_after(&self.app, move |locked| {
            locked.app().deploy_follow.kept.put(readings);
            locked.app().waits_to_judge.notify_one();
            locked.update_deployments(|_, _, _| Applied::unchanged(()))
        })
        .await
    }

    async fn sleep_until(&self, next: Option<Timestamp>) {
        let Some(next) = next else {
            return pending().await;
        };
        let left = next.duration_since(self.app.now());
        let left = Duration::try_from(left).unwrap_or_default();
        tokio::time::sleep(left.clamp(SHORTEST_SLEEP, LONGEST_SLEEP)).await;
    }
}

/// Tells what the reads came to, so that those of an hour can be added up.
fn log(tally: &Tally, queue: &DeployQueue) {
    if tally.calls == 0 {
        return;
    }
    let unfinished = queue
        .entries()
        .iter()
        .filter(|entry| !entry.state.is_finished())
        .count();
    tracing::info!(
        calls = tally.calls,
        entries = unfinished,
        unchanged = tally.unchanged,
        "followed the deploy queue on GitHub"
    );
}

/// The reads that fail, so that a cause is logged once until none fails of it any more.
#[derive(Default)]
struct Failing(Vec<FailingRead>);

struct FailingRead {
    request: Request,
    cause: &'static str,
    at: Timestamp,
}

impl Failing {
    fn note(&mut self, request: &Request, cause: Option<Cause>, now: Timestamp) {
        let is_known = |failing: &[FailingRead], cause| failing.iter().any(|f| f.cause == cause);
        let cause = cause.map(Cause::as_str);
        if let Some(cause) = cause
            && !is_known(&self.0, cause)
        {
            tracing::warn!("cannot follow the deploy queue on GitHub: {cause}");
        }
        self.0.retain(|failing| failing.request != *request);
        self.0.extend(cause.map(|cause| FailingRead {
            request: request.clone(),
            cause,
            at: now,
        }));
    }

    fn forget_old(&mut self, now: Timestamp) {
        self.0
            .retain(|failing| now.duration_since(failing.at) < FAILING_FOR);
    }
}

#[cfg(test)]
mod tests {
    use board_core::deploy_follow::{Read, Repository};

    use super::*;

    fn request(number: u64) -> Request {
        Request {
            repository: Repository {
                owner: "example-org".to_owned(),
                name: "shop".to_owned(),
            },
            read: Read::Pull { number },
        }
    }

    #[test]
    fn a_read_stops_failing_when_it_succeeds_or_is_not_made_any_more() {
        let mut failing = Failing::default();
        let at = |minute: i64| Timestamp::from_second(minute * 60).unwrap();
        failing.note(&request(1), Some(Cause::Timeout), at(0));
        failing.note(&request(1), Some(Cause::Refused), at(1));
        failing.note(&request(2), Some(Cause::Timeout), at(5));
        let causes = |failing: &Failing| failing.0.iter().map(|f| f.cause).collect::<Vec<_>>();
        let (refused, timeout) = (Cause::Refused.as_str(), Cause::Timeout.as_str());
        assert_eq!(causes(&failing), [refused, timeout]);

        failing.forget_old(at(11));
        assert_eq!(causes(&failing), [timeout]);
        failing.note(&request(2), None, at(12));
        assert_eq!(causes(&failing), Vec::<&str>::new());
    }
}
