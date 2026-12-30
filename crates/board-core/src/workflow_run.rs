//! The address of a GitHub Actions workflow run.

use std::sync::LazyLock;

use regex::Regex;

use crate::pull_request::is_url_suffix;

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://github\.com/([A-Za-z0-9-]+)/([A-Za-z0-9_.-]+)/actions/runs/([1-9][0-9]*)")
        .unwrap_or_else(|error| unreachable!("the pattern is valid: {error}"))
});

/// The address of a workflow run: the owner and name of its repository and its id.
///
/// Two addresses are equal when they name the same run: GitHub takes owners and repositories in
/// any letter case.
#[derive(Debug, Clone)]
pub struct WorkflowRun {
    owner: String,
    repository: String,
    id: u64,
}

impl WorkflowRun {
    /// The address `url` is, or `None` when it is not that of a workflow run. A further path, such
    /// as that of an attempt or a job, a query and a fragment are dropped.
    #[must_use]
    pub fn from_url(url: &str) -> Option<Self> {
        let captures = ADDRESS.captures(url)?;
        if !is_url_suffix(&url[captures.get_match().end()..]) {
            return None;
        }
        Some(Self {
            owner: captures[1].to_owned(),
            repository: captures[2].to_owned(),
            id: captures[3].parse().ok()?,
        })
    }

    /// The owner of the repository, as it was written.
    #[must_use]
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The name of the repository without its owner, as it was written.
    #[must_use]
    pub fn repository(&self) -> &str {
        &self.repository
    }

    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// The URL in its normal form.
    #[must_use]
    pub fn url(&self) -> String {
        format!(
            "https://github.com/{}/{}/actions/runs/{}",
            self.owner, self.repository, self.id
        )
    }
}

impl PartialEq for WorkflowRun {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.owner.eq_ignore_ascii_case(&other.owner)
            && self.repository.eq_ignore_ascii_case(&other.repository)
    }
}

impl Eq for WorkflowRun {}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: &str = "https://github.com/example-org/shop.api/actions/runs/9001";

    #[test]
    fn accepted_forms_give_the_parts_and_the_normal_url() {
        for suffix in ["", "/", "/attempts/2", "/job/7", "?pr=1", "#summary"] {
            let run = WorkflowRun::from_url(&format!("{NORMAL}{suffix}")).expect("an address");
            assert_eq!(run.repository(), "shop.api", "{suffix}");
            assert_eq!(run.id(), 9001, "{suffix}");
            assert_eq!(run.url(), NORMAL, "{suffix}");
        }
    }

    #[test]
    fn anything_else_is_no_address() {
        for url in [
            "",
            "https://github.com/example-org/shop/actions/runs/",
            "https://github.com/example-org/shop/actions/runs/0",
            "https://github.com/example-org/shop/actions/runs/9x",
            "https://github.com/example-org/shop/actions/runs/99999999999999999999999",
            "https://github.com/example-org/shop/actions/workflows/ci.yml",
            "https://github.com/example-org/shop/pull/9",
            "http://github.com/example-org/shop/actions/runs/9",
            "https://example.org/example-org/shop/actions/runs/9",
            " https://github.com/example-org/shop/actions/runs/9",
            "https://github.com/example-org/shop/actions/runs/9\n",
        ] {
            assert_eq!(WorkflowRun::from_url(url), None, "{url:?}");
        }
    }

    #[test]
    fn letter_case_of_owner_and_repository_does_not_tell_runs_apart() {
        let run = |url| WorkflowRun::from_url(url).expect("an address");
        assert_eq!(
            run(NORMAL),
            run("https://github.com/Example-Org/Shop.API/actions/runs/9001")
        );
        assert_ne!(
            run(NORMAL),
            run("https://github.com/other-org/shop.api/actions/runs/9001")
        );
    }
}
