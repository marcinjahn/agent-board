//! The name of a branch, as far as one can be asked for.

/// A name that stands for itself wherever a ref is named: by the rules of `git` for ref names, with
/// no pattern and no revision syntax in it, and not to be taken for an option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchName(String);

impl BranchName {
    #[must_use]
    pub fn from_text(name: &str) -> Option<Self> {
        let is_plain = !name.starts_with('-')
            && !name.ends_with('.')
            && !name.contains("..")
            && !name.contains("@{")
            && !name
                .chars()
                .any(|character| character.is_control() || " ~^:?*[\\".contains(character))
            // An empty part stands for an empty name, a `/` at either end and `//`.
            && name
                .split('/')
                // `git` compares `.lock` by its case, as the end of a ref name and not of a file's.
                .all(|part| {
                    !part.is_empty()
                        && !part.starts_with('.')
                        && part.strip_suffix(".lock").is_none()
                });
        is_plain.then(|| Self(name.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_name_is_a_branch_name() {
        for name in [
            "main",
            "feature/add-walks",
            "a.b",
            "release-2.0",
            "a@b",
            "gałąź",
        ] {
            let taken = BranchName::from_text(name).expect(name);
            assert_eq!(taken.as_str(), name);
        }
    }

    #[test]
    fn a_name_that_git_would_not_take_as_it_stands_is_no_branch_name() {
        for name in [
            "",
            "-x",
            "--all",
            "/main",
            "main/",
            "main.",
            "a..b",
            "main..",
            "a//b",
            "main@{1}",
            ".hidden",
            "a/.hidden",
            "main.lock",
            "main.lock/x",
            "a\nb",
            "a\tb",
            "a\0b",
            "a\u{7f}b",
            "a b",
            "main~1",
            "main^",
            "a:b",
            "ma?n",
            "ma*",
            "ma[i]n",
            "a\\b",
        ] {
            assert_eq!(BranchName::from_text(name), None, "{name:?}");
        }
    }
}
