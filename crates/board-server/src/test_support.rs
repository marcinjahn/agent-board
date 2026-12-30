//! Stand-ins for what no test may touch, the push services and the desktop, or wait for, the time,
//! and a look at what the server keeps to itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use board_core::config::Config;
use board_desktop::presence::test_support::PresenceByHand;
use board_desktop::presence::{Presence, PresenceMonitor};
use jiff::Timestamp;

use crate::github::{Github, GithubSettings};
use crate::paired_devices::Clock;
use crate::push::engine::PushParts;
use crate::push::message::PushRequest;
use crate::push::sender::{Failure, Outcome, PushSender};
use crate::state::WallClock;
pub use crate::usage::collector::UsageSnapshot;
use crate::{App, Options};

/// What the server knows of the usage of the Claude subscriptions.
#[must_use]
pub fn usage(app: &App) -> UsageSnapshot {
    app.state.usage.snapshot()
}

/// A way to GitHub that shares the turns of the server's own reads.
#[must_use]
pub fn github(app: &App, settings: GithubSettings) -> Github {
    Github::new(settings, Arc::clone(&app.state.github_turns))
}

/// Takes the place of the push services and of the signal of the user's presence. A push is
/// accepted unless told otherwise, and the user is at this computer until set otherwise.
pub struct PushStandIn {
    pub presence: PresenceByHand,
    service: Arc<Service>,
}

#[derive(Default)]
struct Service {
    unreachable: AtomicBool,
    sent_to: Mutex<Vec<String>>,
}

impl PushSender for Service {
    fn send(&self, request: PushRequest) -> Outcome {
        let address = request.into_http().uri().to_string();
        self.sent_to
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(address);
        if self.unreachable.load(Ordering::SeqCst) {
            Outcome::Failed(Failure::NoConnection)
        } else {
            Outcome::Accepted
        }
    }
}

impl Default for PushStandIn {
    fn default() -> Self {
        Self {
            presence: PresenceByHand::new("by hand", Presence::AtHost),
            service: Arc::default(),
        }
    }
}

impl PushStandIn {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// As [`App::new`], with these stand-ins for push notifications.
    #[must_use]
    pub fn app(&self, config: Config) -> App {
        let service = Arc::clone(&self.service);
        let presence = self.presence.clone();
        App::build(
            config,
            Options {
                push: PushParts {
                    sender: Box::new(move || Ok(service)),
                    presence: Box::new(move |_| {
                        PresenceMonitor::new(vec![Box::new(presence.clone())])
                    }),
                    clock: Arc::new(Timestamp::now),
                },
                ..Options::default()
            },
        )
    }

    /// Makes every later push fail to connect.
    pub fn refuse_connections(&self) {
        self.service.unreachable.store(true, Ordering::SeqCst);
    }

    /// The endpoints that pushes were sent to, oldest first.
    #[must_use]
    pub fn sent_to(&self) -> Vec<String> {
        self.service
            .sent_to
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Takes the place of the clock by which the requests and the deploy queue go. It runs on as that
/// does, ahead of it by what a test advanced it.
#[derive(Clone, Default)]
pub struct WallClockByHand {
    ahead: Arc<Mutex<Duration>>,
}

impl WallClockByHand {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// As [`App::new`], with this clock.
    #[must_use]
    pub fn app(&self, config: Config) -> App {
        let clock = self.clone();
        App::build(
            config,
            Options {
                clock: WallClock(Arc::new(move || clock.now())),
                ..Options::default()
            },
        )
    }

    /// Advances the clock, and has `app` look at once whether something is due by it.
    pub fn advance(&self, app: &App, time: Duration) {
        *self.ahead.lock().unwrap_or_else(PoisonError::into_inner) += time;
        app.state.deploy_follow.wake();
    }

    #[must_use]
    pub fn now(&self) -> Timestamp {
        Timestamp::now() + *self.ahead.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Takes the place of the clocks by which pairing codes and terminal tickets expire and paired
/// devices are used. It runs on as they do, ahead of them by what a test advanced it.
#[derive(Clone, Default)]
pub struct PairingClockByHand {
    ahead: Arc<Mutex<Duration>>,
}

impl PairingClockByHand {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// As [`App::new`], with this clock.
    #[must_use]
    pub fn app(&self, config: Config) -> App {
        let (monotonic, wall) = (self.clone(), self.clone());
        App::build(
            config,
            Options {
                pairing_clock: Clock {
                    monotonic: Arc::new(move || Instant::now() + monotonic.ahead()),
                    wall: Arc::new(move || Timestamp::now() + wall.ahead()),
                },
                ..Options::default()
            },
        )
    }

    pub fn advance(&self, time: Duration) {
        *self.ahead.lock().unwrap_or_else(PoisonError::into_inner) += time;
    }

    fn ahead(&self) -> Duration {
        *self.ahead.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
