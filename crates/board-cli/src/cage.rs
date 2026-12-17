//! Whether the process runs inside an agent cage.

use std::env;
use std::ffi::OsStr;

/// The variable agent-cage sets in every container it starts.
pub const CAGE_VARIABLE: &str = "AGENT_CAGE";

/// Whether `lookup` finds [`CAGE_VARIABLE`] set to a non-empty value.
#[must_use]
pub fn in_cage<T: AsRef<OsStr>>(lookup: impl Fn(&str) -> Option<T>) -> bool {
    lookup(CAGE_VARIABLE).is_some_and(|value| !value.as_ref().is_empty())
}

/// Whether the process runs inside an agent cage.
#[must_use]
pub fn in_this_cage() -> bool {
    in_cage(|name| env::var_os(name))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    fn lookup_of(value: Option<&'static str>) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            assert_eq!(name, CAGE_VARIABLE);
            value.map(OsString::from)
        }
    }

    #[test]
    fn a_set_agent_cage_variable_means_a_cage() {
        assert!(in_cage(lookup_of(Some("1"))));
    }

    #[test]
    fn an_empty_or_unset_agent_cage_variable_means_the_host() {
        assert!(!in_cage(lookup_of(Some(""))));
        assert!(!in_cage(lookup_of(None)));
    }
}
