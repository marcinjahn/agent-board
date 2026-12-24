//! The stand-ins of a sandbox: a launched program is given the hook set as a real `claude` is, and
//! a test sees exactly the arguments it gave.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::process::Command;

use board_session_host::Size;
use pty::{LaunchedArguments, Location, NO_HOOK_SET_EXIT, Sandbox, Terminal, path_arg, report_dir};

const SIZE: Size = Size { cols: 97, rows: 31 };
const LOCATIONS: [Location; 2] = [Location::Host, Location::Cage];

/// How the script of a stand-in is put in place.
type StandIn = fn(&Sandbox, &str, &str);

/// The exit status of a launch in `location` with `args` for its program, and the arguments that
/// the script saw, if it ran.
fn launch(
    sandbox: &Sandbox,
    stand_in: StandIn,
    location: Location,
    args: &[&str],
) -> (Option<i32>, Option<Vec<String>>) {
    let reports = report_dir();
    let recorded = reports.path().join("args");
    let program = match location {
        Location::Host => "claude",
        Location::Cage => "claude-cage",
    };
    stand_in(
        sandbox,
        program,
        &format!(
            "#!/bin/sh\n\
             : >'{recorded}'\n\
             [ $# -eq 0 ] || printf '%s\\000' \"$@\" >'{recorded}'\n",
            recorded = path_arg(&recorded)
        ),
    );
    let terminal = Terminal::new(SIZE);
    let words = [&["launch", "--name", "seen", location.flag(), "--"], args].concat();
    let code = sandbox.start(&terminal, words).wait().code();
    let seen = fs::read_to_string(&recorded)
        .ok()
        .map(|content| content.split_terminator('\0').map(str::to_owned).collect());
    (code, seen)
}

#[test]
fn a_script_and_the_recorded_arguments_hold_what_the_test_gave() {
    for (location, given, seen) in [
        (Location::Host, &[][..], &[][..]),
        (
            Location::Host,
            &["-c", "", "a b\n*", "--", "--settings"],
            &["-c", "", "a b\n*", "--", "--settings"],
        ),
        (Location::Cage, &[], &["--"]),
        (
            Location::Cage,
            &["--mode", "plan"],
            &["--mode", "plan", "--"],
        ),
        (
            Location::Cage,
            &["--mode", "", "--", "-c", "a b\n*", "--", "--settings"],
            &["--mode", "", "--", "-c", "a b\n*", "--", "--settings"],
        ),
    ] {
        let sandbox = Sandbox::new();

        let (_, by_script) = launch(&sandbox, Sandbox::stand_in, location, given);
        let (_, recorded) = launch(&sandbox, Sandbox::stand_in_as_given, location, given);

        assert_eq!(by_script.expect("the script ran"), seen);
        let recorded = recorded.expect("the script ran");
        let arguments = LaunchedArguments::of(location, &recorded).expect("the hook set");
        assert_eq!(arguments.own, seen);
        assert_eq!(recorded.len(), seen.len() + 2, "{recorded:?}");
        assert!(arguments.settings["hooks"]["SessionStart"].is_array());
    }
}

#[test]
fn a_stand_in_that_is_not_given_the_hook_set_ends_with_an_error() {
    for (location, program) in LOCATIONS.into_iter().zip(["claude", "claude-cage"]) {
        for given in [&[][..], &["hello"], &["--", "hello"], &["--", "--settings"]] {
            let sandbox = Sandbox::new();
            sandbox.stand_in(program, "#!/bin/sh\nprintf 'the script ran'\n");

            let output = Command::new(program)
                .args(given)
                .env_clear()
                .envs(sandbox.env())
                .output()
                .expect("the stand-in runs");

            assert_eq!(output.status.code(), Some(NO_HOOK_SET_EXIT), "{given:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            let recorded: Vec<String> = given.iter().map(|&word| word.to_owned()).collect();
            let error = LaunchedArguments::of(location, &recorded).expect_err("no hook set");
            assert!(error.contains("no hook set"), "{error}");
        }
    }
}

#[test]
fn settings_without_hooks_or_in_another_place_are_an_error() {
    let hooks = r#"{"hooks":{}}"#;
    for (location, recorded) in [
        (Location::Host, &["--settings", "{}"][..]),
        (Location::Host, &["-c", "--settings", hooks]),
        (Location::Cage, &["--settings", hooks]),
        (Location::Cage, &["--settings", hooks, "--"]),
        (Location::Cage, &["--", "-c", "--settings", hooks]),
        (Location::Cage, &["--", "--settings", "{}"]),
    ] {
        let recorded: Vec<String> = recorded.iter().map(|&word| word.to_owned()).collect();

        assert!(
            LaunchedArguments::of(location, &recorded).is_err(),
            "{recorded:?}"
        );
    }
}
