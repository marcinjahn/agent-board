//! What the path of a file, relative to the top of its repository, says of showing it.
//!
//! Paths are bytes, as `git` has them: a name need not be UTF-8.

/// The files whose content is never shown. A pattern that ends in `/` names a directory.
const DENIED: [&str; 24] = [
    ".env",
    ".env.*",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "*.jks",
    "*.keystore",
    "*.kdbx",
    "id_rsa*",
    "id_dsa*",
    "id_ecdsa*",
    "id_ed25519*",
    "credentials*",
    "secrets*",
    "*.secret",
    ".npmrc",
    ".netrc",
    ".pypirc",
    "*.tfvars",
    "*.tfstate*",
    ".ssh/",
    ".aws/",
    ".gnupg/",
];

/// The files whose content is shown only when asked for.
const FOLDED: [&str; 6] = [
    "*.lock",
    "package-lock.json",
    "pnpm-lock.yaml",
    "*.min.*",
    "vendor/",
    "dist/",
];

/// The names at the top of the tree of a commit with a conflict, as `jj` writes it for `git`.
const CONFLICT_PREFIXES: [&[u8]; 2] = [b".jjconflict-base-", b".jjconflict-side-"];
const CONFLICT_README: &[u8] = b"JJ-CONFLICT-README";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is no pattern of a file's name, or of a directory's with `/` at its end")]
pub struct PatternError(String);

/// One name, in which `*` stands for any run of bytes, without regard to case.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pattern {
    name: Vec<u8>,
    of_directory: bool,
}

impl Pattern {
    fn new(text: &str) -> Self {
        let directory = text.strip_suffix('/');
        Self {
            name: folded_case(directory.unwrap_or(text).as_bytes()),
            of_directory: directory.is_some(),
        }
    }

    /// Whether the file at `path`, itself in folded case, is meant.
    fn matches(&self, path: &[u8]) -> bool {
        let mut names = path.rsplit(|byte| *byte == b'/');
        let file = names.next();
        if self.of_directory {
            names.any(|directory| matches_name(&self.name, directory))
        } else {
            file.is_some_and(|file| matches_name(&self.name, file))
        }
    }
}

fn matches_name(pattern: &[u8], name: &[u8]) -> bool {
    let (mut at, mut read) = (0, 0);
    // The last `*` passed and how much of the name it has taken in so far.
    let mut star: Option<(usize, usize)> = None;
    while read < name.len() {
        if pattern.get(at) == Some(&b'*') {
            star = Some((at, read));
            at += 1;
        } else if pattern.get(at) == Some(&name[read]) {
            at += 1;
            read += 1;
        } else if let Some((star_at, taken)) = star {
            at = star_at + 1;
            read = taken + 1;
            star = Some((star_at, read));
        } else {
            return false;
        }
    }
    pattern[at..].iter().all(|byte| *byte == b'*')
}

fn folded_case(name: &[u8]) -> Vec<u8> {
    std::str::from_utf8(name).map_or_else(
        |_| name.to_ascii_lowercase(),
        |text| text.to_lowercase().into_bytes(),
    )
}

/// `path` with each of its names in folded case, so that one that is not UTF-8 costs no other.
fn folded_path(path: &[u8]) -> Vec<u8> {
    let names: Vec<Vec<u8>> = path
        .split(|byte| *byte == b'/')
        .map(folded_case)
        .collect();
    names.join(&b'/')
}

fn any_matches(patterns: &[Pattern], path: &[u8]) -> bool {
    let path = folded_path(path);
    patterns.iter().any(|pattern| pattern.matches(&path))
}

/// The files whose content is never shown: a fixed list, to which patterns can only be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DenyList {
    patterns: Vec<Pattern>,
}

impl Default for DenyList {
    fn default() -> Self {
        Self {
            patterns: DENIED.iter().map(|text| Pattern::new(text)).collect(),
        }
    }
}

impl DenyList {
    /// The fixed list and the patterns in `added`.
    ///
    /// # Errors
    ///
    /// When one of them names nothing, or has a `/` anywhere but at its end.
    pub fn with_added<T: AsRef<str>>(
        added: impl IntoIterator<Item = T>,
    ) -> Result<Self, PatternError> {
        let mut list = Self::default();
        for text in added {
            let text = text.as_ref();
            let pattern = Pattern::new(text);
            if pattern.name.is_empty() || pattern.name.contains(&b'/') {
                return Err(PatternError(text.to_owned()));
            }
            list.patterns.push(pattern);
        }
        Ok(list)
    }

    /// Whether the content of a file must not be shown. `old_path` is where a renamed file was:
    /// either name denies it.
    #[must_use]
    pub fn denies(&self, path: &[u8], old_path: Option<&[u8]>) -> bool {
        any_matches(&self.patterns, path)
            || old_path.is_some_and(|old| any_matches(&self.patterns, old))
    }
}

/// Whether the content of a file is left folded, being written by a tool or taken from elsewhere.
#[must_use]
pub fn is_folded(path: &[u8]) -> bool {
    let patterns = FOLDED.map(Pattern::new);
    any_matches(&patterns, path)
}

/// Whether a tree with these names at its top is that of a commit with a conflict.
#[must_use]
pub fn is_conflicted<'a>(top: impl IntoIterator<Item = &'a [u8]>) -> bool {
    top.into_iter().any(|name| {
        name == CONFLICT_README
            || CONFLICT_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn denies(path: &str) -> bool {
        DenyList::default().denies(path.as_bytes(), None)
    }

    #[test]
    fn each_denied_name_counts_in_any_case_and_at_any_depth() {
        let cases = [
            (".env", "env"),
            (".env.local", ".envrc"),
            ("server.pem", "server.pem.txt"),
            ("server.key", "server.keys"),
            ("store.p12", "store.p13"),
            ("store.pfx", "pfx"),
            ("store.jks", "store.jks.md"),
            ("app.keystore", "keystore"),
            ("vault.kdbx", "vault.kdb"),
            ("id_rsa.pub", "my_id_rsa"),
            ("id_dsa", "id-dsa"),
            ("id_ecdsa", "id_ecds"),
            ("id_ed25519.pub", "id_ed2551"),
            ("credentials.json", "aws-credentials"),
            ("secrets.yaml", "my-secrets"),
            ("client.secret", "client.secrets"),
            (".npmrc", "npmrc"),
            (".netrc", "netrc"),
            (".pypirc", "pypirc"),
            ("prod.tfvars", "prod.tfvars.example"),
            ("terraform.tfstate.backup", "tfstate"),
            (".ssh/config", ".ssh"),
            (".aws/config", "aws/config"),
            (".gnupg/pubring.gpg", ".gnupg-old/pubring.gpg"),
        ];
        assert_eq!(cases.len(), DENIED.len());

        for (denied, near_miss) in cases {
            for path in [
                denied.to_owned(),
                denied.to_uppercase(),
                format!("deeply/nested/{denied}"),
            ] {
                assert!(denies(&path), "{path}");
            }
            assert!(!denies(near_miss), "{near_miss}");
        }
    }

    #[test]
    fn a_file_name_pattern_says_nothing_of_a_directory() {
        assert!(!denies("secrets/readme.md"));
        assert!(!denies("certs.pem/readme.md"));
    }

    #[test]
    fn added_patterns_add_to_the_fixed_list() {
        let list = DenyList::with_added(["*.vault", "Private/", "a*b*c"]).expect("patterns");

        for path in [
            "x/prod.VAULT",
            "private/notes.md",
            "axxbyyc",
            ".env",
            ".ssh/config",
        ] {
            assert!(list.denies(path.as_bytes(), None), "{path}");
        }
        for path in ["vault.txt", "private", "axxcyyb", "notes.md"] {
            assert!(!list.denies(path.as_bytes(), None), "{path}");
        }
    }

    #[test]
    fn a_pattern_that_names_nothing_or_a_path_is_refused() {
        for pattern in ["", "/", "a/b", "/a", "a//"] {
            assert_eq!(
                DenyList::with_added([pattern]).err(),
                Some(PatternError(pattern.to_owned())),
                "{pattern:?}"
            );
        }
    }

    #[test]
    fn either_name_of_a_renamed_file_denies_it() {
        let list = DenyList::default();

        assert!(list.denies(b"config/plain.txt", Some(b"config/.env")));
        assert!(list.denies(b"config/.env", Some(b"config/plain.txt")));
        assert!(!list.denies(b"config/new.txt", Some(b"config/old.txt")));
    }

    #[test]
    fn a_name_that_is_not_utf_8_is_matched_by_its_bytes() {
        let list = DenyList::default();

        assert!(list.denies(b"keys/\xff.PEM", None));
        assert!(list.denies(b"\xff/.ENV", None));
        assert!(!list.denies(b"keys/\xff.txt", None));
    }

    #[test]
    fn generated_and_vendored_files_are_folded() {
        for (folded, near_miss) in [
            ("Cargo.lock", "lock.rs"),
            ("web/package-lock.json", "web/package.json"),
            ("pnpm-lock.yaml", "pnpm-workspace.yaml"),
            ("assets/app.min.js", "assets/admin.js"),
            ("third/vendor/lib.go", "third/vendor"),
            ("dist/index.js", "distance/index.js"),
        ] {
            assert!(is_folded(folded.as_bytes()), "{folded}");
            assert!(!is_folded(near_miss.as_bytes()), "{near_miss}");
        }
    }

    #[test]
    fn a_conflict_shows_at_the_top_of_its_tree() {
        for name in [
            ".jjconflict-base-0",
            ".jjconflict-side-1",
            "JJ-CONFLICT-README",
        ] {
            let top: [&[u8]; 2] = [b"src", name.as_bytes()];
            assert!(is_conflicted(top), "{name}");
        }
        let top: [&[u8]; 3] = [b"src", b".jjconflict", b"JJ-CONFLICT-README.md"];
        assert!(!is_conflicted(top));
    }
}
