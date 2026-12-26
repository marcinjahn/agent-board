//! A `gh`, a `systemd-run` and a `systemctl` that only fail, for the `PATH` of every process that
//! is or may start a board server.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Writes them into `directory`, which goes ahead of every directory that may hold real ones.
pub fn write_failing_programs(directory: &Path) {
    for (name, refusal) in [
        ("gh", "this test has no GitHub"),
        ("systemd-run", "this test has no user manager"),
        ("systemctl", "this test has no user manager"),
    ] {
        let script = directory.join(name);
        fs::write(
            &script,
            format!("#!/bin/sh\nprintf '{refusal}\\n' >&2\nexit 1\n"),
        )
        .expect("a failing stand-in");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))
            .expect("an executable stand-in");
    }
}
