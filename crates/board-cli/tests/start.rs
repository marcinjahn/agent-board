//! Starting a session from the page, end to end: a real board server on a stand-in desktop, whose
//! window manager runs the terminal command on a real pseudo-terminal, so the real launcher hosts
//! the session.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;

use pty::{Desktop, FIRST_OUTPUT, PATIENCE, path_arg, wait_until};
use serde_json::json;
use tempfile::TempDir;

/// What `claude` does in a started session: it says it runs, and waits.
const ANNOUNCING_CLAUDE: &str =
    "#!/bin/sh\nprintf 'claude stand-in runs\\n'\nexec /bin/sleep 600\n";
const DIRECTORY_NAME: &str = "harbor-app";

#[test]
fn a_session_starts_in_a_window_on_a_new_workspace_and_the_desktop_returns() {
    let desktop = Desktop::new();
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    desktop.sandbox.stand_in("claude", ANNOUNCING_CLAUDE);
    let board = desktop.serve_board(&[]);
    let projects = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a projects directory");
    let directory = projects.path().join(DIRECTORY_NAME);
    fs::create_dir(&directory).expect("the session's directory");
    let directory = fs::canonicalize(&directory).expect("a canonical directory");
    let directory = path_arg(&directory);

    let reply = board.http(
        "POST",
        "/api/start",
        Some(&json!({"directory": directory, "location": "host"})),
    );

    assert_eq!(
        reply,
        Some((
            200,
            json!({"name": DIRECTORY_NAME, "startingTerminal": true})
        ))
    );
    let launcher = board.entry();
    let terminal_calls = desktop.terminal_calls();
    assert_eq!(
        terminal_calls
            .iter()
            .map(|call| call.words.clone())
            .collect::<Vec<_>>(),
        [[
            "-e",
            path_arg(&launcher),
            "launch",
            "--host",
            "--name",
            DIRECTORY_NAME,
            "--cwd",
            directory,
            "--",
        ]
        .map(str::to_owned)
        .to_vec()]
    );
    let requests = desktop.umbriel_requests();
    let spawned_line = requests
        .get(1)
        .and_then(|request| request.get(1))
        .cloned()
        .unwrap_or_default();
    assert!(spawned_line.starts_with("alacritty -e "), "{requests:?}");
    assert_eq!(
        requests,
        [
            ["workspace-switch", "--index", "2", "--output", FIRST_OUTPUT]
                .map(str::to_owned)
                .to_vec(),
            vec!["spawn".to_owned(), spawned_line],
            ["workspace-switch", "--index", "1", "--output", FIRST_OUTPUT]
                .map(str::to_owned)
                .to_vec(),
            vec!["window-focus".to_owned(), earlier_window.clone()],
        ]
    );

    let spawned = desktop.wait_for_spawns(1);
    desktop.wait_for_spawned_output(spawned[0].pid, b"claude stand-in runs");
    let listing = desktop
        .sandbox
        .command(["list"])
        .output()
        .expect("list runs");
    let listing = String::from_utf8_lossy(&listing.stdout);
    // A session that cannot be reached shows `-` where a running one shows its location.
    assert!(
        listing
            .lines()
            .any(|line| line.split_whitespace().take(2).eq([DIRECTORY_NAME, "host"])),
        "{listing}"
    );
    let started = board.wait_for_events("session_started", 1, PATIENCE);
    assert_eq!(started.len(), 1, "{started:?}");
    assert_eq!(started[0]["name"], DIRECTORY_NAME);
    assert_eq!(started[0]["location"], "host");
    assert_eq!(started[0]["directory"], directory);
    assert_eq!(desktop.focused_window(), Some(earlier_window));
    assert!(!desktop.sandbox.a_default_stand_in_ran());

    let ended = desktop
        .sandbox
        .command(["kill", DIRECTORY_NAME])
        .output()
        .expect("kill runs");
    assert!(ended.status.success(), "{ended:?}");
    wait_until(
        || !desktop.sandbox.socket_path(DIRECTORY_NAME).exists(),
        PATIENCE,
        "the session to end",
    );
}
