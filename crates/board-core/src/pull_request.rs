//! The address of a pull request on GitHub.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::ser::{Serialize, SerializeStruct, Serializer};

/// Matches an address up to its number; what may come before and after it differs between a text
/// that is an address and a text that holds one.
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https://github\.com/([A-Za-z0-9-]+)/([A-Za-z0-9_.-]+)/pull/([1-9][0-9]*)")
        .unwrap_or_else(|error| unreachable!("the pattern is valid: {error}"))
});

/// The address of a pull request: its owner, repository and number.
///
/// Two addresses are equal when they name the same pull request: GitHub takes owners and
/// repositories in any letter case. It is serialised as its `url`, `repo` and `number`.
#[derive(Debug, Clone)]
pub struct PullRequest {
    owner: String,
    repository: String,
    number: u64,
}

impl PullRequest {
    /// The address `url` is, or `None` when it is not that of a pull request. A further path, a
    /// query and a fragment are dropped.
    #[must_use]
    pub fn from_url(url: &str) -> Option<Self> {
        let captures = ADDRESS.captures(url)?;
        let address = captures.get_match();
        let rest = &url[address.end()..];
        (address.start() == 0 && is_url_suffix(rest))
            .then(|| Self::from_captures(&captures))
            .flatten()
    }

    /// The address a printed text tells of: the first that stands alone on its line, else the
    /// first anywhere in the text. A number that runs on into a letter, a digit, `_` or `-` is not
    /// that of an address.
    #[must_use]
    pub fn find_in(text: &str) -> Option<Self> {
        let alone = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.contains(char::is_whitespace))
            .find_map(Self::from_url);
        alone.or_else(|| {
            ADDRESS
                .captures_iter(text)
                .filter(|captures| {
                    !text[captures.get_match().end()..].starts_with(|next: char| {
                        next.is_alphanumeric() || matches!(next, '_' | '-')
                    })
                })
                .find_map(|captures| Self::from_captures(&captures))
        })
    }

    /// `None` for a number that does not fit 64 bits, which no repository has.
    fn from_captures(captures: &Captures<'_>) -> Option<Self> {
        Some(Self {
            owner: captures[1].to_owned(),
            repository: captures[2].to_owned(),
            number: captures[3].parse().ok()?,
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

    /// The repository as `<owner>/<repository>`.
    #[must_use]
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.repository)
    }

    #[must_use]
    pub const fn number(&self) -> u64 {
        self.number
    }

    /// The URL in its normal form.
    #[must_use]
    pub fn url(&self) -> String {
        format!(
            "https://github.com/{}/{}/pull/{}",
            self.owner, self.repository, self.number
        )
    }
}

/// Whether `rest`, what follows an address in a text, only leads further into what it names: a
/// path, a query, a fragment or nothing.
pub(crate) fn is_url_suffix(rest: &str) -> bool {
    rest.is_empty() || (rest.starts_with(['/', '?', '#']) && !rest.contains('\n'))
}

impl PartialEq for PullRequest {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
            && self.owner.eq_ignore_ascii_case(&other.owner)
            && self.repository.eq_ignore_ascii_case(&other.repository)
    }
}

impl Eq for PullRequest {}

impl Serialize for PullRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut address = serializer.serialize_struct("PullRequest", 3)?;
        address.serialize_field("url", &self.url())?;
        address.serialize_field("repo", &self.full_name())?;
        address.serialize_field("number", &self.number)?;
        address.end()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NORMAL: &str = "https://github.com/example-owner/example-repo/pull/42";

    fn url_of(address: Option<PullRequest>) -> Option<String> {
        address.map(|address| address.url())
    }

    #[test]
    fn an_address_gives_its_parts() {
        let address =
            PullRequest::from_url("https://github.com/Example-Owner/example_repo.rs/pull/7")
                .expect("an address");

        assert_eq!(address.owner(), "Example-Owner");
        assert_eq!(address.repository(), "example_repo.rs");
        assert_eq!(address.full_name(), "Example-Owner/example_repo.rs");
        assert_eq!(address.number(), 7);
        assert_eq!(
            address.url(),
            "https://github.com/Example-Owner/example_repo.rs/pull/7"
        );
    }

    #[test]
    fn accepted_forms_give_the_normal_url() {
        for suffix in [
            "",
            "/",
            "/files",
            "/files#diff-1",
            "?tab=checks",
            "#issuecomment-1",
        ] {
            let url = format!("{NORMAL}{suffix}");
            assert_eq!(
                url_of(PullRequest::from_url(&url)).as_deref(),
                Some(NORMAL),
                "{url}"
            );
        }
        let largest = format!("https://github.com/o/r/pull/{}", u64::MAX);
        assert_eq!(
            PullRequest::from_url(&largest).map(|address| address.number()),
            Some(u64::MAX)
        );
    }

    #[test]
    fn anything_else_is_no_address() {
        for url in [
            "",
            "https://github.com/o/r/pull/new/branch",
            "https://github.com/o/r/pull/",
            "https://github.com/o/r/pull/0",
            "https://github.com/o/r/pull/042",
            "https://github.com/o/r/pull/-1",
            "https://github.com/o/r/pull/42x",
            "https://github.com/o/r/pull/42-x",
            "https://github.com/o/r/pull/99999999999999999999999",
            "https://github.com/o/r/pulls/42",
            "https://github.com/o/r/issues/42",
            "https://github.com/o/pull/42",
            "https://github.com/o_o/r/pull/42",
            "http://github.com/o/r/pull/42",
            "https://www.github.com/o/r/pull/42",
            "https://gitlab.com/o/r/pull/42",
            "https://github.com.example.org/o/r/pull/42",
            "-https://github.com/o/r/pull/42",
            " https://github.com/o/r/pull/42",
            "https://github.com/o/r/pull/42 ",
            "https://github.com/o /r/pull/42",
            "https://github.com/o/r/pull/42\n",
            "https://github.com/o/r/pull/42/a\nb",
            "see https://github.com/o/r/pull/42",
        ] {
            assert_eq!(PullRequest::from_url(url), None, "{url:?}");
        }
    }

    #[test]
    fn letter_case_of_owner_and_repository_does_not_tell_addresses_apart() {
        let address = |url| PullRequest::from_url(url).expect("an address");
        let written = address("https://github.com/Example-Owner/Example-Repo/pull/42");

        assert_eq!(written, address(NORMAL));
        for other in [
            "https://github.com/example-owner/example-repo/pull/43",
            "https://github.com/example-owner/other-repo/pull/42",
            "https://github.com/other-owner/example-repo/pull/42",
        ] {
            assert_ne!(written, address(other), "{other}");
        }
    }

    #[test]
    fn an_address_is_found_in_printed_text() {
        let cases = [
            (format!("{NORMAL}\n"), NORMAL),
            (format!("Creating pull request\r\n  {NORMAL}  \r\n"), NORMAL),
            (format!("Opened {NORMAL}."), NORMAL),
            (format!("(see {NORMAL})"), NORMAL),
            (format!("a pull request exists:\n{NORMAL}"), NORMAL),
            (
                format!("follows https://github.com/o/r/pull/1 closely\n{NORMAL}\n"),
                NORMAL,
            ),
            (
                format!("commented: {NORMAL}#issuecomment-9 done\n{NORMAL}\n"),
                NORMAL,
            ),
            (format!("{NORMAL}#issuecomment-9\n"), NORMAL),
            (
                "first https://github.com/o/r/pull/1 then https://github.com/o/r/pull/2".to_owned(),
                "https://github.com/o/r/pull/1",
            ),
            (
                format!("not https://github.com/o/r/pull/1x but {NORMAL} is"),
                NORMAL,
            ),
        ];

        for (text, found) in cases {
            assert_eq!(
                url_of(PullRequest::find_in(&text)).as_deref(),
                Some(found),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_text_without_an_address_gives_none() {
        for text in [
            "",
            "Everything up-to-date",
            "https://github.com/o/r/pull/new/branch",
            "https://github.com/o/r/pull/0",
            "https://github.com/o/r/pull/12abc",
            "https://github.com/o/r/pull/12_ and https://github.com/o/r/pull/12-1",
            "https://github.com/o/r/pull/12é",
            "https://github.com/o/r/pull/99999999999999999999999",
        ] {
            assert_eq!(PullRequest::find_in(text), None, "{text:?}");
        }
    }

    #[test]
    fn it_is_serialised_with_its_url_repository_and_number() {
        let address = PullRequest::from_url(&format!("{NORMAL}/files")).expect("an address");

        assert_eq!(
            serde_json::to_value(&address).expect("serialises"),
            json!({"url": NORMAL, "repo": "example-owner/example-repo", "number": 42})
        );
    }
}
