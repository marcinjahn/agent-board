//! The board's HTTP application.

mod activity;
mod addresses;
mod assets;
mod caller;
mod caller_kinds;
mod callers_record;
pub mod cleanup;
mod controllable;
mod deploy_facts;
mod deploy_follow;
mod deploy_lines;
mod deploy_queue;
mod deployment_waits;
mod directory_checks;
mod ending;
mod error;
mod finishing;
pub mod github;
mod handlers;
mod hub_start;
mod images;
mod initiative_readings;
mod machine;
mod moves;
mod name_check;
mod own_tab;
mod paired_devices;
mod pipeline;
mod plan_answers;
mod plan_facts;
mod program_checks;
mod prompt_turns;
mod pull_request_refresh;
mod push;
mod refused_names;
mod report_wishes;
mod repository_reads;
mod resumed_starts;
mod routes;
mod security_headers;
mod session_hosts;
mod session_keys;
mod session_messages;
mod session_runs;
mod start;
mod starting;
#[cfg(test)]
mod starting_fixture;
mod state;
mod tag_edge;
mod task_activities;
mod task_changes;
mod terminal;
#[cfg(feature = "test-support")]
pub mod test_support;
mod titles;
mod typed_delivery;
mod usage;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::HeaderValue;
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, X_FRAME_OPTIONS};
use board_core::config::Config;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;

pub use crate::addresses::{AddressState, ListenStates};
pub use crate::caller::OwnersChannel;
pub use crate::github::{
    Checks, GithubSettings, NotRead, PrState, PullRequestReading, read_commit_checks,
    read_pull_request,
};
pub use crate::machine::MachineSettings;
pub use crate::name_check::{NameCheckSettings, NameCheckSources};
use crate::paired_devices::Clock;
pub use crate::pull_request_refresh::PullRequestRefreshSettings;
use crate::push::engine::PushParts;
pub use crate::push::subscriptions::MAX_SUBSCRIPTIONS as MAX_PUSH_SUBSCRIPTIONS;
pub use crate::repository_reads::{ReadSettings, UserConfiguration};
pub use crate::session_hosts::SessionHostTimings;
pub use crate::start::{RegistrationWaits, StartTimings};
use crate::state::{AppState, WallClock};
pub use crate::typed_delivery::DeliveryTimings;
pub use crate::usage::UsageRunSettings;

/// What an [`App`] may be given besides its configuration.
#[derive(Default)]
struct Options {
    name_check: NameCheckSettings,
    launcher: Option<PathBuf>,
    start_timings: StartTimings,
    session_host_timings: SessionHostTimings,
    push: PushParts,
    pairing_clock: Clock,
    clock: WallClock,
}

/// The board server minus its socket: the service that answers every request, and the handle
/// that stops it.
#[derive(Clone)]
pub struct App {
    router: Router,
    state: Arc<AppState>,
    pull_request_refresh: PullRequestRefreshSettings,
    sweep_interval: Duration,
    titles_interval: Duration,
    usage_runs: UsageRunSettings,
    machine: MachineSettings,
    shutdown: CancellationToken,
}

impl App {
    /// A board application over the state directory of the configuration, which answers requests
    /// for the host names of its port only.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self::build(config, Options::default())
    }

    /// As [`App::new`], with the name check asking as `settings` say.
    #[must_use]
    pub fn with_name_check(config: Config, settings: NameCheckSettings) -> Self {
        Self::build(
            config,
            Options {
                name_check: settings,
                ..Options::default()
            },
        )
    }

    /// As [`App::new`], starting sessions from the page with `launcher`, the checkout's
    /// `bin/agent-board`. A server without one cannot start sessions.
    #[must_use]
    pub fn with_launcher(config: Config, launcher: impl Into<PathBuf>) -> Self {
        Self::with_start_timings(config, launcher, StartTimings::default())
    }

    /// As [`App::with_launcher`], with the waits of a start given by `timings`.
    #[must_use]
    pub fn with_start_timings(
        config: Config,
        launcher: impl Into<PathBuf>,
        timings: StartTimings,
    ) -> Self {
        Self::build(
            config,
            Options {
                launcher: Some(launcher.into()),
                start_timings: timings,
                ..Options::default()
            },
        )
    }

    /// As [`App::new`], with the waits for the session hosts it ends or types into given by
    /// `timings`.
    #[must_use]
    pub fn with_session_host_timings(config: Config, timings: SessionHostTimings) -> Self {
        Self::build(
            config,
            Options {
                session_host_timings: timings,
                ..Options::default()
            },
        )
    }

    fn build(config: Config, options: Options) -> Self {
        let shutdown = CancellationToken::new();
        let state = Arc::new(
            AppState::new(config, shutdown.clone(), options.name_check)
                .starting_with(options.launcher, options.start_timings)
                .waiting_for_session_hosts(options.session_host_timings)
                .pushing_with(options.push)
                .pairing_by(options.pairing_clock)
                .going_by(options.clock),
        );
        let router = Router::new()
            .fallback(pipeline::handle)
            .with_state(Arc::clone(&state))
            .layer(RequestBodyLimitLayer::new(pipeline::MAX_BODY_BYTES))
            .layer(SetResponseHeaderLayer::if_not_present(
                CACHE_CONTROL,
                HeaderValue::from_static("no-store"),
            ))
            // Outermost, so that no reply goes without them.
            .layer(SetResponseHeaderLayer::overriding(
                CONTENT_SECURITY_POLICY,
                security_headers::content_security_policy(),
            ))
            .layer(SetResponseHeaderLayer::overriding(
                X_FRAME_OPTIONS,
                security_headers::FRAME_OPTIONS,
            ));
        Self {
            router,
            state,
            pull_request_refresh: PullRequestRefreshSettings::default(),
            sweep_interval: typed_delivery::SWEEP_INTERVAL,
            titles_interval: titles::PASS_INTERVAL,
            usage_runs: UsageRunSettings::default(),
            machine: MachineSettings::default(),
            shutdown,
        }
    }

    /// The application with its pull requests refreshed as `settings` say, in place of every
    /// minute with the `gh` found on `PATH`. The deployments are followed with the same `gh`.
    #[must_use]
    pub fn refreshing_pull_requests(mut self, settings: PullRequestRefreshSettings) -> Self {
        self.pull_request_refresh = settings;
        self
    }

    /// The application with the repositories behind the changes of a task read as `settings` say,
    /// in place of with the `git` found on `PATH`. Their private directory is not taken: that of
    /// the configuration stays.
    #[must_use]
    pub fn reading_repositories_with(self, settings: ReadSettings) -> Self {
        self.state.read_repositories_with(settings);
        self
    }

    /// The application with its boards looked through for input to type every `interval`, in place
    /// of every fifteen seconds.
    #[must_use]
    pub const fn sweeping_every(mut self, interval: Duration) -> Self {
        self.sweep_interval = interval;
        self
    }

    /// The application with the titles of its sessions read every `interval`, in place of every two
    /// seconds.
    #[must_use]
    pub const fn reading_titles_every(mut self, interval: Duration) -> Self {
        self.titles_interval = interval;
        self
    }

    /// The application with the usage read as `settings` say, in place of with the `systemd-run`
    /// and `systemctl` found on `PATH`.
    #[must_use]
    pub fn running_usage_with(mut self, settings: UsageRunSettings) -> Self {
        self.usage_runs = settings;
        self
    }

    /// The application with the CPU and memory of the machine and its sessions read as `settings`
    /// say, in place of every five seconds from the system's files and without a runtime
    /// directory.
    #[must_use]
    pub fn reading_machine_with(mut self, settings: MachineSettings) -> Self {
        self.machine = settings;
        self
    }

    /// The service to serve, or to call in a test.
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// The record of which listen addresses are listening, which the code that binds the sockets
    /// updates.
    #[must_use]
    pub fn listen_states(&self) -> &ListenStates {
        &self.state.listen_states
    }

    /// Cancelled when `POST /api/shutdown` is answered, which asks the server to stop.
    #[must_use]
    pub const fn shutdown(&self) -> &CancellationToken {
        &self.shutdown
    }

    /// Finishes once the terminal relay of every page, every typed delivery and every sending of a
    /// session tag has ended, at once when there is none. Once the shutdown handle is cancelled,
    /// each relay ends after closing its page as going away, each of the others after the message
    /// it is sending, and no new one starts.
    pub async fn connections_closed(&self) {
        self.state.page_relays.close();
        tokio::join!(
            self.state.page_relays.wait(),
            self.state.typed_deliveries.finished(),
            self.state.tag_senders.finished()
        );
    }

    /// Starts what the server does on its own, apart from answering requests: keeping the titles
    /// that Claude Code gives the sessions, keeping the state and checks of open pull requests
    /// and of what the plans of initiatives name, following the deploy queue on GitHub, unless that
    /// is switched off, answering what the sessions wait for, keeping the images directory within
    /// its limits,
    /// typing the input that is due into its sessions, telling the session hosts the session tags
    /// once, sending the push notifications that are due, when they are on, reading the usage of
    /// the Claude subscriptions, when that is on, sampling the CPU and memory of the machine and
    /// its sessions while they are asked for, and checking that the local name is answered with the
    /// board's addresses, when the machine has a local name. They run on the current Tokio runtime
    /// until the shutdown handle is cancelled, and the handle returned finishes once all of them
    /// have.
    #[must_use]
    pub fn spawn_background(&self) -> Option<JoinHandle<()>> {
        let mut tasks = JoinSet::new();
        tasks.spawn(titles::keep_forever(
            Arc::clone(&self.state),
            self.titles_interval,
            self.shutdown.clone(),
        ));
        tasks.spawn(pull_request_refresh::refresh_forever(
            Arc::clone(&self.state),
            self.pull_request_refresh.clone(),
            self.shutdown.clone(),
        ));
        if self.state.config.deploy_follow {
            tasks.spawn(deploy_follow::follow_forever(
                Arc::clone(&self.state),
                self.pull_request_refresh.github.clone(),
                self.shutdown.clone(),
            ));
        }
        tasks.spawn(deployment_waits::judge_forever(
            Arc::clone(&self.state),
            self.sweep_interval,
            self.shutdown.clone(),
        ));
        tasks.spawn(images::keep_bounded(
            Arc::clone(&self.state),
            self.shutdown.clone(),
        ));
        tasks.spawn(machine::sampler::run(
            Arc::clone(&self.state),
            self.machine.clone(),
            self.shutdown.clone(),
        ));
        tasks.spawn(tag_edge::resume(Arc::clone(&self.state)));
        tasks.spawn(typed_delivery::resume(Arc::clone(&self.state)));
        tasks.spawn(typed_delivery::sweep(
            Arc::clone(&self.state),
            self.sweep_interval,
            self.shutdown.clone(),
        ));
        if self.state.config.listen.local_name().is_some() {
            tasks.spawn(name_check::schedule::run(
                Arc::clone(&self.state),
                self.shutdown.clone(),
            ));
        }
        if let Ok(push) = &self.state.push {
            tasks.spawn(Arc::clone(push).run(Arc::clone(&self.state), self.shutdown.clone()));
        }
        if self.state.config.usage.enabled {
            tasks.spawn(usage::collector::run(
                Arc::clone(&self.state),
                self.usage_runs.clone(),
                self.shutdown.clone(),
            ));
        }
        Some(tokio::spawn(async move {
            let mut panicked = None;
            while let Some(finished) = tasks.join_next().await {
                if let Err(error) = finished
                    && error.is_panic()
                {
                    panicked.get_or_insert(error.into_panic());
                }
            }
            // Resuming does not run the panic hook again, so the panic is reported once, and the
            // handle fails as the task's own handle would.
            if let Some(payload) = panicked {
                std::panic::resume_unwind(payload);
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use board_core::config::{PushSettings, StartSettings, TaskActivitySetting, UsageSettings};
    use board_core::listen::ListenAddresses;
    use board_session_host::end::EndTimings;

    use super::*;

    fn new_app() -> App {
        App::new(Config {
            state_dir: "/nonexistent/state".into(),
            port: 47433,
            projects_dir: "/nonexistent/projects".into(),
            deploy_owners: BTreeSet::new(),
            listen: ListenAddresses::default(),
            control_sockets: None,
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(None),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
        })
    }

    #[test]
    fn a_new_application_reads_the_titles_every_two_seconds() {
        assert_eq!(new_app().titles_interval, Duration::from_secs(2));
    }

    #[test]
    fn a_new_application_gives_an_ending_ten_seconds_and_five_after_force() {
        assert_eq!(
            new_app().state.session_host_timings.ending,
            EndTimings {
                grace: Duration::from_secs(10),
                after_force: Duration::from_secs(5),
            }
        );
    }

    #[test]
    fn a_new_application_gives_each_step_of_a_typed_delivery_five_seconds() {
        assert_eq!(
            new_app().state.session_host_timings.delivery,
            DeliveryTimings {
                handshake: Duration::from_secs(5),
                write: Duration::from_secs(5),
                close: Duration::from_secs(5),
            }
        );
    }
}
