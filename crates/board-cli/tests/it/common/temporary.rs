//! The check that a board a test runs lies in temporary directories only. A board server removes
//! what it finds of old sessions, so one pointed elsewhere would delete a user's data.

use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Panics unless `directory` lies below the system's temporary directory or the one Cargo gives
/// integration tests. One that does not exist yet is placed by its nearest ancestor that does.
pub fn assert_temporary(directory: &Path) {
    let roots = [
        std::env::temp_dir(),
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
    ]
    .map(|root| root.canonicalize().expect("a temporary root"));
    let existing = directory
        .ancestors()
        .find(|ancestor| ancestor.symlink_metadata().is_ok())
        .and_then(|ancestor| ancestor.canonicalize().ok());
    assert!(
        !directory
            .components()
            .any(|component| component == Component::ParentDir)
            && existing.is_some_and(|existing| roots.iter().any(|root| existing.starts_with(root))),
        "not a temporary directory: {}",
        directory.display()
    );
}

/// [`assert_temporary`] for the state directory and, when it has them, the runtime and private
/// directories of the board that `command` is about to run on. Call it once the command's
/// environment is complete.
pub fn assert_temporary_board(command: &Command) {
    let variable = |wanted: &str| {
        command
            .get_envs()
            .find_map(|(name, value)| (name == wanted).then_some(value).flatten())
            .map(Path::new)
    };
    assert_temporary(variable("AGENT_BOARD_STATE").expect("a state directory"));
    for name in ["AGENT_BOARD_RUNTIME_DIR", "AGENT_BOARD_PRIVATE_DIR"] {
        if let Some(directory) = variable(name) {
            assert_temporary(directory);
        }
    }
}
