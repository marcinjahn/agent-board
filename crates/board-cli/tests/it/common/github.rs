//! A `gh` that only fails, for the `PATH` of every process that is or may start a board server.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Writes the `gh` into `directory`, which goes ahead of every directory that may hold a real one.
pub fn write_failing_gh(directory: &Path) {
    let script = directory.join("gh");
    fs::write(
        &script,
        "#!/bin/sh\nprintf 'this test has no GitHub\\n' >&2\nexit 1\n",
    )
    .expect("a gh stand-in");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("an executable gh");
}
