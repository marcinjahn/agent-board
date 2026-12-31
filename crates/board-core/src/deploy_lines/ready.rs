//! When a pull request is ready to merge, and which are to be read to know it.

use crate::deploy_follow::DeployReadings;
use crate::deploy_queue::DeployQueue;

/// Whether a pull request is ready to merge. `review_decision` is GitHub's, which is absent or
/// empty when no review is required, and `checks_pass` also holds for one without checks.
#[must_use]
pub fn is_ready(
    is_open: bool,
    is_draft: bool,
    review_decision: Option<&str>,
    checks_pass: bool,
) -> bool {
    let is_reviewed = matches!(review_decision, None | Some("" | "APPROVED"));
    is_open && !is_draft && is_reviewed && checks_pass
}

/// The addresses of the pull requests of the entries that are not finished and not known to be
/// merged or closed, each once.
#[must_use]
pub fn pulls_to_read(queue: &DeployQueue, readings: &DeployReadings) -> Vec<String> {
    queue
        .entries()
        .iter()
        .filter(|entry| {
            entry.number.is_some() && !entry.state.is_finished() && !readings.has_left_review(entry)
        })
        .map(|entry| entry.url.clone())
        .collect()
}
