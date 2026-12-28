//! The addresses of a phase's commits on GitHub.

use super::CommitId;
use crate::commit_address::CommitAddress;
use crate::pull_request::PullRequest;

/// The repository on GitHub that a recorded address is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostedRepository {
    owner: String,
    name: String,
}

impl HostedRepository {
    /// The repository of the commit's address, else of the pull request's; `None` when neither is
    /// one.
    #[must_use]
    pub fn of(commit_url: Option<&CommitAddress>, pr_url: Option<&str>) -> Option<Self> {
        commit_url
            .and_then(|address| Self::named(address.owner(), address.repository()))
            .or_else(|| {
                let address = PullRequest::from_url(pr_url?)?;
                Self::named(address.owner(), address.repository())
            })
    }

    /// `None` for a name that a browser would take for a step in the path, which would lead to
    /// another page.
    fn named(owner: &str, name: &str) -> Option<Self> {
        let is_step = |name: &str| matches!(name, "." | "..");
        (!is_step(owner) && !is_step(name)).then(|| Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    /// The page that compares `head` with `base`.
    #[must_use]
    pub fn compare_url(&self, base: &CommitId, head: &CommitId) -> String {
        format!(
            "https://github.com/{}/{}/compare/{base}...{head}",
            self.owner, self.name
        )
    }

    #[must_use]
    pub fn commit_url(&self, id: &CommitId) -> String {
        format!(
            "https://github.com/{}/{}/commit/{id}",
            self.owner, self.name
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(digit: char) -> CommitId {
        CommitId::from_text(&digit.to_string().repeat(40)).expect("an id")
    }

    #[test]
    fn the_addresses_are_built_from_the_repository_of_a_recorded_one() {
        let commit = format!("https://github.com/owner/repo/commit/{}", id('a'));
        let commit = CommitAddress::from_url(&commit).expect("an address");
        let pull_request = "https://github.com/owner/repo/pull/7/files?plain=1";

        for repository in [
            HostedRepository::of(Some(&commit), None),
            HostedRepository::of(None, Some(pull_request)),
        ] {
            let repository = repository.expect("a repository");
            assert_eq!(
                repository.compare_url(&id('1'), &id('2')),
                format!(
                    "https://github.com/owner/repo/compare/{}...{}",
                    id('1'),
                    id('2')
                )
            );
            assert_eq!(
                repository.commit_url(&id('3')),
                format!("https://github.com/owner/repo/commit/{}", id('3'))
            );
        }
    }

    #[test]
    fn without_an_address_of_github_there_is_no_repository() {
        assert_eq!(HostedRepository::of(None, None), None);
        assert_eq!(
            HostedRepository::of(None, Some("https://example.org/owner/repo/pull/7")),
            None
        );
    }

    #[test]
    fn a_step_in_a_path_is_no_name_of_an_owner() {
        for step in [".", ".."] {
            assert_no_repository(step, "repo");
        }
    }

    #[test]
    fn a_step_in_a_path_is_no_name_of_a_repository() {
        for step in [".", ".."] {
            assert_no_repository("owner", step);
        }
    }

    fn assert_no_repository(owner: &str, name: &str) {
        let page = format!("https://github.com/{owner}/{name}");
        let commit = CommitAddress::from_url(&format!("{page}/commit/{}", id('a')));
        let pull_request = format!("{page}/pull/7");

        assert_eq!(HostedRepository::of(commit.as_ref(), None), None, "{page}");
        assert_eq!(
            HostedRepository::of(None, Some(&pull_request)),
            None,
            "{page}"
        );
    }
}
