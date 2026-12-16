//! The name other machines on the local network can reach this machine by.
//!
//! The host's mDNS responder announces `<host name>.local`, and Tailscale's short name is the host
//! name as well, so the board answers to both.

const MAX_NAME_LENGTH: usize = 253;
const MAX_LABEL_LENGTH: usize = 63;
const LOCAL_SUFFIX: &str = ".local";

/// The host name of this machine, from which its local name `<host name>.local` follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalName {
    host_name: String,
}

impl LocalName {
    /// The local name for the machine called `host_name`, or `None` when `host_name` is not a
    /// valid DNS name or names the machine `localhost`.
    ///
    /// The kernel may hold a full name such as `workstation.example.com`; the host name is its
    /// first label, in lower case.
    #[must_use]
    pub fn from_host_name(host_name: &str) -> Option<Self> {
        if host_name.is_empty()
            || host_name.len() > MAX_NAME_LENGTH
            || !host_name.split('.').all(is_label)
        {
            return None;
        }
        let first = host_name.split('.').next()?.to_ascii_lowercase();
        (first != "localhost").then_some(Self { host_name: first })
    }

    /// The local name of the machine this process runs on, or `None` when the kernel holds no
    /// usable host name.
    #[must_use]
    pub fn of_this_machine() -> Option<Self> {
        let node_name = rustix::system::uname();
        Self::from_host_name(&node_name.nodename().to_string_lossy())
    }

    /// The bare host name, such as `workstation`.
    #[must_use]
    pub fn host_name(&self) -> &str {
        &self.host_name
    }

    /// The local name, such as `workstation.local`.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{}{LOCAL_SUFFIX}", self.host_name)
    }
}

fn is_label(label: &str) -> bool {
    (1..=MAX_LABEL_LENGTH).contains(&label.len())
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host_name_of(value: &str) -> Option<String> {
        LocalName::from_host_name(value).map(|name| name.host_name().to_owned())
    }

    #[test]
    fn a_single_label_is_lowercased() {
        assert_eq!(host_name_of("workstation").as_deref(), Some("workstation"));
        assert_eq!(host_name_of("a").as_deref(), Some("a"));
        assert_eq!(host_name_of("pc-01").as_deref(), Some("pc-01"));
    }

    #[test]
    fn a_full_name_gives_its_first_label() {
        assert_eq!(
            host_name_of("workstation.example.com").as_deref(),
            Some("workstation")
        );
    }

    #[test]
    fn the_local_name_is_the_host_name_under_local() {
        let name = LocalName::from_host_name("workstation").expect("a valid host name");
        assert_eq!(name.host_name(), "workstation");
        assert_eq!(name.name(), "workstation.local");
    }

    #[test]
    fn a_value_that_is_not_a_dns_name_gives_nothing() {
        let long_label = "a".repeat(64);
        let label = "a".repeat(63);
        let long_name = [label.as_str(), &label, &label, &"a".repeat(62)].join(".");
        assert_eq!(long_name.len(), 254);
        for value in [
            "",
            "-bad",
            "bad-",
            "under_score",
            "has space",
            "é",
            "a..b",
            ".lead",
            "trail.",
            "ok.-bad",
            "ok.bad-.com",
            "(none)",
            &long_label,
            &long_name,
        ] {
            assert_eq!(LocalName::from_host_name(value), None, "{value:?}");
        }
    }

    #[test]
    fn the_longest_valid_values_are_kept() {
        let label = "a".repeat(63);
        assert!(LocalName::from_host_name(&label).is_some());
        let name = [label.as_str(), &label, &label, &"a".repeat(61)].join(".");
        assert_eq!(name.len(), 253);
        assert!(LocalName::from_host_name(&name).is_some());
    }

    #[test]
    fn localhost_is_not_a_local_name() {
        assert_eq!(LocalName::from_host_name("localhost"), None);
        assert_eq!(LocalName::from_host_name("LocalHost"), None);
        assert_eq!(LocalName::from_host_name("localhost.localdomain"), None);
    }

    #[test]
    fn reading_this_machine_does_not_panic() {
        let _ = LocalName::of_this_machine();
    }
}
