//! Which `git` is new enough for the reads.

use std::path::Path;

use super::ReadFailure;
use super::git::{Call, Git};

/// The major and minor number of the first `git` that has every option of the reads.
const LEAST: (u32, u32) = (2, 45);

impl Git {
    /// Asks `git` for its version, where it finds no repository.
    pub(super) async fn require_supported(&self) -> Result<(), ReadFailure> {
        let call = Call::new(Path::new("/")).arguments(["version"]);
        let output = self.read(call).await?;
        match version(&output) {
            Some(version) if version >= LEAST => Ok(()),
            _ => Err(ReadFailure::GitTooOld),
        }
    }
}

/// The major and minor number in what `git version` prints. Builds add to the end of it, as in
/// `2.47.1.windows.2` and `2.46.2 (Apple Git-154)`.
fn version(output: &[u8]) -> Option<(u32, u32)> {
    let mut numbers = std::str::from_utf8(output)
        .ok()?
        .strip_prefix("git version ")?
        .split_whitespace()
        .next()?
        .split('.')
        .map(|number| number.parse().ok());
    Some((numbers.next()??, numbers.next()??))
}
