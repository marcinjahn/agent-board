//! How a session is named: given, or after the directory its program starts in.

use std::path::Path;

use super::SessionName;

/// How long a name derived from a directory may be, which leaves room for a numeric suffix within
/// a session name's length.
const BASE_LENGTH: usize = 60;
/// The name a directory with nothing to name it by is given.
const FALLBACK_BASE: &str = "session";
/// The last suffix tried when the name a directory yields is taken.
const LAST_SUFFIX: u32 = 999;

/// Where a session's name comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionNaming {
    /// The name was asked for, and is used as it is.
    Given(SessionName),
    /// The name is derived from a directory: the base, else the base with a suffix `-2`, `-3`, ...
    /// up to `-999`.
    FromDirectory(SessionName),
}

impl SessionNaming {
    /// Names the session after `directory`'s own name.
    #[must_use]
    pub fn from_directory(directory: &Path) -> Self {
        Self::FromDirectory(base_name(directory))
    }

    /// The names to try claiming, in order.
    pub fn candidates(&self) -> impl Iterator<Item = SessionName> {
        let (first, base) = match self {
            Self::Given(name) => (name.clone(), None),
            Self::FromDirectory(base) => (base.clone(), Some(base.clone())),
        };
        let with_suffixes = base.into_iter().flat_map(|base| {
            (2..=LAST_SUFFIX).filter_map(move |suffix| format!("{base}-{suffix}").parse().ok())
        });
        std::iter::once(first).chain(with_suffixes)
    }
}

/// The last component of `directory` mapped to the session-name alphabet: every character outside
/// ASCII letters, digits, `.`, `_` and `-` becomes `-`, leading `.` and `-` are stripped and the
/// result is cut to [`BASE_LENGTH`] bytes. A directory that leaves nothing is named `session`.
fn base_name(directory: &Path) -> SessionName {
    let component = directory
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());
    let mapped: String = component
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .collect();
    let stripped = mapped.trim_start_matches(['.', '-']);
    // Everything left is ASCII, so any byte offset is a character boundary.
    let cut = &stripped[..stripped.len().min(BASE_LENGTH)];
    let base = if cut.is_empty() { FALLBACK_BASE } else { cut };
    // Valid by construction: only allowed characters, not empty, short, no leading `.` or `-`.
    SessionName(base.to_owned())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    fn base_of(directory: &str) -> String {
        base_name(Path::new(directory)).to_string()
    }

    fn name(value: &str) -> SessionName {
        value.parse().unwrap()
    }

    #[test]
    fn a_directory_is_named_by_its_last_component() {
        assert_eq!(base_of("/home/user/code/board"), "board");
        assert_eq!(base_of("/home/user/code/board/"), "board");
        assert_eq!(base_of("api-v2_x.y"), "api-v2_x.y");
    }

    #[test]
    fn characters_outside_the_name_alphabet_become_hyphens() {
        assert_eq!(base_of("/work/my project"), "my-project");
        assert_eq!(base_of("/work/it's \"x\""), "it-s--x-");
        assert_eq!(base_of("/work/zażółć"), "za----");
        let invalid_utf8 = Path::new(OsStr::from_bytes(b"/work/a\xffb"));
        assert_eq!(base_name(invalid_utf8).as_str(), "a-b");
    }

    #[test]
    fn leading_dots_and_hyphens_are_stripped() {
        assert_eq!(base_of("/work/.config"), "config");
        assert_eq!(base_of("/work/-x"), "x");
        assert_eq!(base_of("/work/.-.-name.-"), "name.-");
        assert_eq!(base_of("/work/ x"), "x");
    }

    #[test]
    fn a_long_name_is_cut_to_sixty_bytes() {
        let long = format!("/work/{}", "a".repeat(100));
        assert_eq!(base_of(&long), "a".repeat(60));
        let accented = format!("/work/a{}", "ż".repeat(100));
        assert_eq!(base_of(&accented), format!("a{}", "-".repeat(59)));
    }

    #[test]
    fn a_directory_with_nothing_to_name_it_by_is_named_session() {
        for directory in ["/", "", "/work/..", "/work/...", "/work/---", "/work/.-"] {
            assert_eq!(base_of(directory), "session", "{directory:?}");
        }
    }

    #[test]
    fn a_given_name_is_the_only_candidate() {
        let naming = SessionNaming::Given(name("api"));

        assert_eq!(naming.candidates().collect::<Vec<_>>(), [name("api")]);
    }

    #[test]
    fn a_name_from_a_directory_is_followed_by_suffixes_from_two_to_999() {
        let naming = SessionNaming::from_directory(Path::new("/work/board"));

        let candidates: Vec<_> = naming.candidates().collect();

        assert_eq!(candidates.len(), 999);
        assert_eq!(
            candidates[..3],
            [name("board"), name("board-2"), name("board-3")]
        );
        assert_eq!(candidates[998], name("board-999"));
    }

    #[test]
    fn the_longest_base_still_gets_valid_suffixes() {
        let naming = SessionNaming::from_directory(Path::new(&format!("/work/{}", "a".repeat(80))));

        let last = naming.candidates().last().unwrap();

        assert_eq!(last.as_str(), format!("{}-999", "a".repeat(60)));
    }
}
