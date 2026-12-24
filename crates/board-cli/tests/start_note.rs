//! The start note: what the hook of its own in the launcher's hook set tells a session, and what
//! it makes of the session's Bash commands. The launched sessions are stand-ins that run the
//! hooks and the commands as Claude Code does.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use common::{Board, Output};
use pty::{HookedSession, LinkedWorld, Location, hook_sample, hooked_world, path_arg};

const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const PLACES: [Location; 2] = [Location::Host, Location::Cage];

fn input() -> String {
    let mut input = hook_sample("SessionStart--startup");
    input["session_id"] = json!(SID);
    input.to_string()
}

/// Runs `start-note` for a board that nothing serves, and checks that it started nothing.
fn start_note(board: &Board, stdin: &str, env: &[(&str, &str)]) -> Output {
    let output = board.sb_with(&["start-note"], stdin, env);
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
    assert!(!board.answers());
    output
}

/// The text that `output` adds to the session's context.
fn context(output: &Output) -> String {
    assert!(output.success(), "{output:?}");
    assert_eq!(output.stderr, "");
    let printed: Value = serde_json::from_str(&output.stdout).expect("JSON on stdout");
    let text = printed["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("the context");
    assert_eq!(
        printed,
        json!({"hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": text,
        }})
    );
    text.to_owned()
}

/// A directory with the path of a file in it that is not there yet.
fn environment_file() -> (TempDir, PathBuf) {
    let scratch = TempDir::new().expect("a temporary directory");
    let file = scratch.path().join("environment");
    (scratch, file)
}

/// The note of a session whose Bash commands find the launcher by its name.
fn short_note(board: &Board) -> String {
    let (_scratch, file) = environment_file();
    context(&start_note(
        board,
        &input(),
        &[("CLAUDE_ENV_FILE", path_arg(&file))],
    ))
}

#[test]
fn the_note_with_the_short_command() {
    let board = Board::without_service();

    insta::assert_snapshot!(short_note(&board));
}

#[test]
fn the_note_with_the_full_path() {
    let board = Board::without_service();

    let note = context(&start_note(&board, &input(), &[]));

    insta::assert_snapshot!(board.redact(&note));
}

#[test]
fn the_note_holds_no_session_id_and_names_neither_a_skill_nor_watching() {
    let board = Board::without_service();

    for note in [
        short_note(&board),
        context(&start_note(&board, &input(), &[])),
    ] {
        assert!(!note.contains(SID), "{note}");
        assert!(!note.to_lowercase().contains("watch"), "{note}");
        let on_skills: Vec<&str> = note
            .lines()
            .filter(|line| line.to_lowercase().contains("skill"))
            .collect();
        assert_eq!(
            on_skills,
            [
                "- Only this main session writes to the board. A subagent does so only for a row a \
                 skill hands it."
            ]
        );
    }
}

#[test]
fn without_a_file_to_write_the_note_has_the_full_path() {
    let board = Board::without_service();
    let by_path = context(&start_note(&board, &input(), &[]));
    let (scratch, _) = environment_file();
    let in_no_directory = scratch.path().join("missing/environment");

    for file in ["", path_arg(scratch.path()), path_arg(&in_no_directory)] {
        let output = start_note(&board, &input(), &[("CLAUDE_ENV_FILE", file)]);

        assert_eq!(context(&output), by_path, "{file:?}");
    }
    assert!(by_path.contains(path_arg(&board.entry())));
}

#[test]
fn bad_input_and_a_headless_run_give_nothing_and_leave_the_file_alone() {
    let board = Board::without_service();
    let (_scratch, file) = environment_file();
    let named = ("CLAUDE_ENV_FILE", path_arg(&file));

    for stdin in ["", "not json", "[]", "null", r#"{"source": "startup"}"#] {
        let output = start_note(&board, stdin, &[named]);

        assert_eq!(output, Output::of(0, ""), "{stdin:?}");
    }
    let headless = [named, ("CLAUDE_CODE_ENTRYPOINT", "sdk-cli")];
    assert_eq!(start_note(&board, &input(), &headless), Output::of(0, ""));
    assert!(!file.exists());

    let interactive = [named, ("CLAUDE_CODE_ENTRYPOINT", "cli")];
    assert_ne!(context(&start_note(&board, &input(), &interactive)), "");
    assert!(file.exists());
}

/// A launched session with the file that Claude Code names to its `SessionStart` hooks.
struct Started<'a> {
    session: HookedSession<'a>,
    _scratch: TempDir,
    file: PathBuf,
}

impl<'a> Started<'a> {
    fn launch(world: &'a LinkedWorld, location: Location, launch_args: &[&str]) -> Self {
        let session = HookedSession::launch_with(world, "noted", location, launch_args);
        let (scratch, file) = environment_file();
        Self {
            session,
            _scratch: scratch,
            file,
        }
    }

    /// What a `SessionStart` hook that runs `command` leaves.
    fn start_hook(&self, command: &str) -> Output {
        let mut input = hook_sample("SessionStart--startup");
        input["session_id"] = json!(self.session.sid);
        let script = format!(
            "export CLAUDE_ENV_FILE='{}'; {command}",
            path_arg(&self.file)
        );
        self.session.observe(&script, &input.to_string())
    }

    /// What each `SessionStart` hook that Claude Code waits for leaves, but those that succeed and
    /// say nothing.
    fn start_hooks(&self) -> Vec<Output> {
        self.session
            .waited_for_commands("SessionStart")
            .into_iter()
            .map(|command| self.start_hook(command))
            .filter(|output| *output != Output::of(0, ""))
            .collect()
    }

    /// What the Bash command `command` leaves, in a shell that first reads the file.
    fn bash(&self, command: &str) -> Output {
        self.bash_without_the_file(&format!(". '{}'; {command}", path_arg(&self.file)))
    }

    fn bash_without_the_file(&self, command: &str) -> Output {
        let script = format!(
            "export CLAUDE_CODE_SESSION_ID='{}'; {command}",
            self.session.sid
        );
        self.session.observe(&script, "")
    }
}

/// What a user-settings entry runs for the board instruction.
fn instruction(world: &LinkedWorld) -> String {
    format!(
        "'{}' instruction 2>/dev/null || true",
        path_arg(&world.board.entry())
    )
}

#[test]
fn a_launched_session_runs_the_calls_of_the_note_as_they_are_written() {
    for location in PLACES {
        let world = hooked_world();
        let started = Started::launch(&world, location, &[]);
        started.session.start();
        let in_a_cage = matches!(location, Location::Cage);
        assert_eq!(started.session.environment_names_the_board(), !in_a_cage);

        let [output] = &started.start_hooks()[..] else {
            panic!("one hook that says something");
        };

        let note = context(output);
        assert!(note.contains("`session-board` is on your PATH"), "{note}");
        let unprepared = started.bash_without_the_file("session-board show");
        assert_eq!(unprepared.code, Some(127), "{unprepared:?}");

        let shown = started.bash("session-board show");
        assert!(shown.success(), "{shown:?}");
        let shown: Value = serde_json::from_str(&shown.stdout).expect("the session as JSON");
        assert_eq!(shown["controllable"], true, "{shown}");

        let added = started.bash(r#"session-board item a '{"title": "A"}'"#);
        assert!(added.success(), "{added:?}");
        let item = world.board.board_item(&started.session.sid, "a");
        assert_eq!(item["title"], "A");

        let decision: Vec<&str> = note
            .lines()
            .skip_while(|line| !line.ends_with("<<'JSON'"))
            .take(3)
            .map(str::trim_start)
            .collect();
        let decided = started.bash(&decision.join("\n").replace("<id>", "pick-one"));
        assert!(decided.success(), "{decided:?}");
        let item = world.board.board_item(&started.session.sid, "pick-one");
        assert_eq!(item["kind"], "decision");
    }
}

#[test]
fn a_session_that_starts_again_finds_the_same_commands() {
    let world = hooked_world();
    let started = Started::launch(&world, Location::Cage, &[]);
    let environment = "printf '%s %s' \"$PATH\" \"$SESSION_BOARD_STATE\"";

    started.start_hooks();
    let once = started.bash(environment);
    started.start_hooks();
    let twice = started.bash(environment);

    assert!(once.success(), "{once:?}");
    assert_eq!(twice, once);
    let path = once.stdout.split(' ').next().expect("the PATH");
    let last = path.rsplit(':').next().expect("a directory");
    assert_eq!(Some(Path::new(last)), world.board.entry().parent());
}

#[test]
fn a_session_with_the_start_note_is_not_given_the_board_instruction_besides() {
    for location in PLACES {
        let world = hooked_world();
        let started = Started::launch(&world, location, &[]);
        let instruction = instruction(&world);

        let notes: Vec<Output> = started
            .start_hooks()
            .into_iter()
            .chain([started.start_hook(&instruction)])
            .filter(|output| !output.stdout.is_empty())
            .collect();

        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(context(&notes[0]).contains("`session-board` is on your PATH"));
        // Only the capability's name keeps the instruction silent here.
        let without_the_name = started.start_hook(&format!(
            "export CLAUDE_SESSION_BOARD_CAPABILITIES=events,typing; {instruction}"
        ));
        assert!(context(&without_the_name).contains(&started.session.sid));
    }
}

#[test]
fn a_session_without_a_hook_set_is_given_the_board_instruction() {
    for location in PLACES {
        let world = hooked_world();
        world.sandbox.choose_hook_set("none");
        let started = Started::launch(&world, location, &[]);

        assert_eq!(started.start_hooks(), []);
        let text = context(&started.start_hook(&instruction(&world)));

        let opening = format!(
            "This session's id is `{}`; the board helper is `{}`",
            started.session.sid,
            path_arg(&world.board.entry())
        );
        assert!(text.contains(&opening), "{text}");
        assert!(text.contains("create its tab"), "{text}");
        assert!(!started.file.exists());
    }
}

#[test]
fn a_session_start_hook_of_the_users_own_settings_is_kept_beside_the_note() {
    let own = json!({"hooks": {"SessionStart": [
        {"hooks": [{"type": "command", "command": "printf 'their own'"}]}
    ]}})
    .to_string();
    for (location, launch_args) in [
        (Location::Host, &["--settings", &own][..]),
        (Location::Cage, &["--", "--settings", &own]),
    ] {
        let world = hooked_world();
        let started = Started::launch(&world, location, launch_args);

        let (theirs, notes): (Vec<Output>, Vec<Output>) = started
            .start_hooks()
            .into_iter()
            .partition(|output| output.stdout == "their own");

        assert_eq!(theirs, [Output::of(0, "their own")]);
        let [note] = &notes[..] else {
            panic!("one note: {notes:?}");
        };
        assert!(context(note).starts_with("Session board: "));
    }
}
