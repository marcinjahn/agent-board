//! The name check: whether the machine's local name (`workstation.local`) is answered, over
//! multicast DNS, with an address the board listens on.

pub(crate) mod message;
pub(crate) mod query;

/// What one name check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameCheckOutcome {
    /// The local name was answered with one of the addresses the query went out from.
    Passed,
    /// The local name was answered, but only with other addresses.
    OtherAddresses,
    NotAnswered,
}

impl NameCheckOutcome {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::OtherAddresses => "other addresses",
            Self::NotAnswered => "not answered",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NameCheckOutcome;

    #[test]
    fn outcomes_have_their_reported_names() {
        assert_eq!(NameCheckOutcome::Passed.as_str(), "passed");
        assert_eq!(NameCheckOutcome::OtherAddresses.as_str(), "other addresses");
        assert_eq!(NameCheckOutcome::NotAnswered.as_str(), "not answered");
    }
}
