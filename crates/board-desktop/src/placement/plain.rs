//! The plain placement: the terminal command runs as a transient unit of the user manager, and
//! the window manager is left alone.

use std::path::PathBuf;

use crate::transient_unit::{TransientUnits, UnitError};
use crate::user_manager::UserEnvironment;

use super::{
    Opened, Opening, Placed, Placement, PlacementError, SessionWatch, SpawnFailure, StartKind,
    Timings, WindowManagerFailure,
};

const DESCRIPTION: &str = "Agent board: session terminal";

/// Starts the terminal command in a [transient unit](TransientUnits) and waits until the watch
/// finds what runs in it.
#[derive(Debug, Clone)]
pub struct PlainPlacement {
    units: TransientUnits,
}

impl PlainPlacement {
    /// A placement that runs `systemd_run`, with the given waits.
    #[must_use]
    pub fn new(systemd_run: impl Into<PathBuf>, timings: Timings) -> Self {
        Self {
            units: TransientUnits::new(systemd_run, timings),
        }
    }
}

impl Placement for PlainPlacement {
    fn open(
        &self,
        opening: &Opening<'_>,
        watch: &mut dyn SessionWatch,
    ) -> Result<Opened, PlacementError> {
        match self
            .units
            .start_session(DESCRIPTION, opening.command, watch)
        {
            Ok(()) => Ok(Placed::Unplaced.into()),
            Err(UnitError::NotStarted(detail)) => {
                Err(PlacementError::Spawn(SpawnFailure::Program(detail)))
            }
            Err(UnitError::Stopped) => Err(PlacementError::Stopped),
            Err(UnitError::TimedOut) => Err(PlacementError::SessionTimeout),
        }
    }

    /// Always [`StartKind::Ordinary`]: the window manager is left alone, so whether a monitor is
    /// powered makes no difference to a start.
    fn start_kind(&self, _: &UserEnvironment) -> Result<StartKind, WindowManagerFailure> {
        Ok(StartKind::Ordinary)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    use tempfile::TempDir;

    use super::super::Stopped;
    use super::*;

    /// A `systemd-run` stand-in that records its arguments, each followed by a NUL, in `args`
    /// next to it and then runs `body`.
    struct StandIn {
        directory: TempDir,
    }

    impl StandIn {
        fn new(body: &str) -> Self {
            let directory = TempDir::new().expect("temporary directory is created");
            let script = directory.path().join("systemd-run");
            let record = directory.path().join("args");
            fs::write(
                &script,
                format!(
                    "#!/bin/sh\nprintf '%s\\0' \"$@\" > '{}'\n{body}\n",
                    record.display()
                ),
            )
            .expect("script is written");
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("mode is set");
            Self { directory }
        }

        fn path(&self) -> PathBuf {
            self.directory.path().join("systemd-run")
        }

        fn arguments(&self) -> Vec<String> {
            let recorded = fs::read(self.directory.path().join("args")).expect("arguments exist");
            recorded
                .split(|byte| *byte == 0)
                .filter(|argument| !argument.is_empty())
                .map(|argument| String::from_utf8_lossy(argument).into_owned())
                .collect()
        }
    }

    /// Answers from a script, then keeps saying the session host is not up.
    struct Scripted {
        answers: VecDeque<Result<Option<Vec<u32>>, Stopped>>,
        asked: usize,
    }

    impl Scripted {
        fn new(answers: impl IntoIterator<Item = Result<Option<Vec<u32>>, Stopped>>) -> Self {
            Self {
                answers: answers.into_iter().collect(),
                asked: 0,
            }
        }
    }

    impl SessionWatch for Scripted {
        fn window_ancestry(&mut self) -> Result<Option<Vec<u32>>, Stopped> {
            self.asked += 1;
            self.answers.pop_front().unwrap_or(Ok(None))
        }
    }

    fn quick() -> Timings {
        Timings {
            request: Duration::from_secs(10),
            focus: Duration::from_millis(100),
            appear: Duration::from_millis(300),
            poll: Duration::from_millis(5),
        }
    }

    fn open(
        stand_in: &StandIn,
        timings: Timings,
        watch: &mut Scripted,
    ) -> Result<Opened, PlacementError> {
        let environment = UserEnvironment::default();
        PlainPlacement::new(stand_in.path(), timings).open(
            &Opening {
                command: "alacritty -e 'launch' 'it'",
                session_output: Some("DP-3"),
                environment: &environment,
            },
            watch,
        )
    }

    #[test]
    fn the_command_runs_as_a_transient_unit_of_the_user_manager() {
        let stand_in = StandIn::new("exit 0");

        open(&stand_in, quick(), &mut Scripted::new([Ok(Some(vec![1]))])).expect("session opens");

        assert_eq!(
            stand_in.arguments(),
            [
                "--user",
                "--collect",
                "--quiet",
                "--expand-environment=no",
                "--description=Agent board: session terminal",
                "--",
                "/bin/sh",
                "-c",
                "alacritty -e 'launch' 'it'"
            ]
        );
    }

    #[test]
    fn a_dollar_in_the_command_reaches_the_shell_as_given() {
        let command = "foot 'launch' '--name' '${HOME}' '--' 'count the $$'";
        let stand_in = StandIn::new("exit 0");
        let environment = UserEnvironment::default();

        PlainPlacement::new(stand_in.path(), quick())
            .open(
                &Opening {
                    command,
                    session_output: None,
                    environment: &environment,
                },
                &mut Scripted::new([Ok(Some(vec![1]))]),
            )
            .expect("session opens");

        let arguments = stand_in.arguments();
        let options: Vec<&str> = arguments
            .iter()
            .map(String::as_str)
            .take_while(|argument| *argument != "--")
            .collect();
        assert!(
            options.contains(&"--expand-environment=no"),
            "{arguments:?}"
        );
        assert_eq!(arguments.last().map(String::as_str), Some(command));
    }

    #[test]
    fn the_unit_is_described_without_anything_of_its_command() {
        let environment = UserEnvironment::default();
        let [first, second] = [
            "alacritty -e 'launch' '--name' 'amber' '--cwd' '/work/orchard'",
            "foot 'launch' '--name' 'cobalt' '--cwd' '/srv/lighthouse'",
        ]
        .map(|command| {
            let stand_in = StandIn::new("exit 0");
            PlainPlacement::new(stand_in.path(), quick())
                .open(
                    &Opening {
                        command,
                        session_output: None,
                        environment: &environment,
                    },
                    &mut Scripted::new([Ok(Some(vec![1]))]),
                )
                .expect("session opens");
            let mut arguments = stand_in.arguments();
            let end_of_options = arguments
                .iter()
                .position(|argument| argument == "--")
                .expect("options end");
            assert_eq!(arguments.last().map(String::as_str), Some(command));
            arguments.truncate(end_of_options);
            arguments
        });

        assert_eq!(first, second);
        assert!(
            first.contains(&"--description=Agent board: session terminal".to_owned()),
            "{first:?}"
        );
        for word in [
            "alacritty",
            "foot",
            "amber",
            "cobalt",
            "orchard",
            "lighthouse",
        ] {
            assert!(
                first.iter().all(|argument| !argument.contains(word)),
                "{word}: {first:?}"
            );
        }
    }

    #[test]
    fn a_failing_systemd_run_is_a_spawn_error_with_its_output() {
        let stand_in = StandIn::new("echo 'Failed to connect to bus' >&2; exit 1");
        let mut watch = Scripted::new([Ok(Some(vec![1]))]);

        let result = open(&stand_in, quick(), &mut watch);

        assert!(
            matches!(&result, Err(PlacementError::Spawn(SpawnFailure::Program(detail))) if detail == "Failed to connect to bus"),
            "{result:?}"
        );
        assert_eq!(watch.asked, 0);
    }

    #[test]
    fn a_failing_systemd_run_without_output_is_a_spawn_error_with_its_status() {
        let stand_in = StandIn::new("exit 7");

        let result = open(&stand_in, quick(), &mut Scripted::new([]));

        assert!(
            matches!(&result, Err(PlacementError::Spawn(SpawnFailure::Program(detail))) if detail.contains("exit status: 7")),
            "{result:?}"
        );
    }

    #[test]
    fn a_systemd_run_that_cannot_run_is_a_spawn_error() {
        let environment = UserEnvironment::default();
        let placement = PlainPlacement::new("/nonexistent/systemd-run", quick());

        let result = placement.open(
            &Opening {
                command: "true",
                session_output: None,
                environment: &environment,
            },
            &mut Scripted::new([]),
        );

        assert!(
            matches!(&result, Err(PlacementError::Spawn(SpawnFailure::Program(detail))) if detail.starts_with("systemd-run cannot be started")),
            "{result:?}"
        );
    }

    #[test]
    fn a_systemd_run_past_its_deadline_is_a_spawn_error() {
        let stand_in = StandIn::new("sleep 5");
        let timings = Timings {
            request: Duration::from_millis(100),
            ..quick()
        };

        let result = open(&stand_in, timings, &mut Scripted::new([]));

        assert!(
            matches!(&result, Err(PlacementError::Spawn(SpawnFailure::Program(detail))) if detail.starts_with("systemd-run did not answer")),
            "{result:?}"
        );
    }

    #[test]
    fn the_session_host_coming_up_is_waited_for() {
        let stand_in = StandIn::new("exit 0");
        let mut watch = Scripted::new([Ok(None), Ok(None), Ok(Some(vec![42, 41]))]);

        let result = open(&stand_in, quick(), &mut watch);

        assert_eq!(result.expect("session comes up"), Placed::Unplaced.into());
        assert_eq!(watch.asked, 3);
    }

    #[test]
    fn a_stopping_watch_stops_the_wait() {
        let stand_in = StandIn::new("exit 0");
        let mut watch = Scripted::new([Ok(None), Err(Stopped)]);

        let result = open(&stand_in, quick(), &mut watch);

        assert!(matches!(result, Err(PlacementError::Stopped)), "{result:?}");
        assert_eq!(watch.asked, 2);
    }

    #[test]
    fn a_session_host_that_never_comes_up_is_a_session_timeout() {
        let stand_in = StandIn::new("exit 0");
        let started = Instant::now();

        let result = open(&stand_in, quick(), &mut Scripted::new([]));

        assert!(
            matches!(result, Err(PlacementError::SessionTimeout)),
            "{result:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn every_start_is_ordinary_and_asking_runs_nothing() {
        let stand_in = StandIn::new("exit 0");
        let placement = PlainPlacement::new(stand_in.path(), quick());

        let kind = placement.start_kind(&UserEnvironment::default());

        assert_eq!(kind, Ok(StartKind::Ordinary));
        assert!(!stand_in.directory.path().join("args").exists());
    }
}
