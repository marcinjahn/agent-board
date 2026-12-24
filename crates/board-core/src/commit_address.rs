//! The address of a commit on GitHub.

use std::sync::LazyLock;

use regex::Regex;
use serde::ser::{Serialize, Serializer};

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://github\.com/([A-Za-z0-9-]+)/([A-Za-z0-9_.-]+)/commit/([0-9a-f]{40})$")
        .unwrap_or_else(|error| unreachable!("the pattern is valid: {error}"))
});

/// The address of a commit: its owner, repository and full hash. It is serialised as its `url`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitAddress {
    owner: String,
    repository: String,
    sha: String,
}

impl CommitAddress {
    /// The address `url` is, or `None` when it is not exactly that of a commit: nothing may come
    /// before or after it, and the hash is the whole one in lower case.
    #[must_use]
    pub fn from_url(url: &str) -> Option<Self> {
        let captures = ADDRESS.captures(url)?;
        Some(Self {
            owner: captures[1].to_owned(),
            repository: captures[2].to_owned(),
            sha: captures[3].to_owned(),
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

    /// The hash of the commit, 40 hexadecimal digits.
    #[must_use]
    pub fn sha(&self) -> &str {
        &self.sha
    }

    #[must_use]
    pub fn url(&self) -> String {
        format!(
            "https://github.com/{}/{}/commit/{}",
            self.owner, self.repository, self.sha
        )
    }
}

impl Serialize for CommitAddress {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.url())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn an_address_gives_its_parts() {
        let url = format!("https://github.com/Example-Owner/example_repo.rs/commit/{SHA}");
        let address = CommitAddress::from_url(&url).expect("an address");

        assert_eq!(address.owner(), "Example-Owner");
        assert_eq!(address.repository(), "example_repo.rs");
        assert_eq!(address.sha(), SHA);
        assert_eq!(address.url(), url);
        assert_eq!(
            serde_json::to_value(&address).expect("serialises"),
            json!(url)
        );
    }

    #[test]
    fn anything_else_is_no_address() {
        let normal = format!("https://github.com/o/r/commit/{SHA}");
        assert!(CommitAddress::from_url(&normal).is_some());
        for url in [
            String::new(),
            "https://github.com/o/r/commit/".to_owned(),
            format!("https://github.com/o/r/commit/{}", &SHA[..39]),
            format!("{normal}0"),
            format!("https://github.com/o/r/commit/{}", SHA.to_uppercase()),
            format!("https://github.com/o/r/commit/{}g", &SHA[..39]),
            format!("{normal}/"),
            format!("{normal}?diff=split"),
            format!("{normal}#diff-1"),
            format!("{normal}\n"),
            format!(" {normal}"),
            format!("see {normal}"),
            format!("http://github.com/o/r/commit/{SHA}"),
            format!("https://www.github.com/o/r/commit/{SHA}"),
            format!("https://github.com.example.org/o/r/commit/{SHA}"),
            format!("https://github.com/o/commit/{SHA}"),
            format!("https://github.com/o_o/r/commit/{SHA}"),
            format!("https://github.com/o/r r/commit/{SHA}"),
            format!("https://github.com/o/r/commits/{SHA}"),
            format!("https://github.com/o/r/pull/1/commits/{SHA}"),
        ] {
            assert_eq!(CommitAddress::from_url(&url), None, "{url:?}");
        }
    }
}
