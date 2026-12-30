//! What a start is known by until its session has registered.

/// A number nobody can have or guess, for a word made of it.
pub(crate) fn random_number() -> Result<u128, getrandom::Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(u128::from_ne_bytes(bytes))
}

/// A word nobody can have or guess, which the launcher can be given as the value of an option.
pub(crate) fn random_word() -> Result<String, getrandom::Error> {
    // Not base64, which may begin with a hyphen and so look like an option to the launcher.
    random_number().map(|number| format!("{number:032x}"))
}

/// What a start that the board watches is known by: that of a conversation resumed and that of a
/// deploy hub. Its launcher is given it and its session host tells it, so that a session started by
/// hand is never taken for the one of the start.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct StartId(String);

impl StartId {
    pub fn random() -> Result<Self, getrandom::Error> {
        random_word().map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether a session host that tells `told` was started by this start. Nothing else says so:
    /// names are used again, and a session started by hand may have the name of the launcher.
    pub fn is_told_by(&self, told: Option<&str>) -> bool {
        told == Some(self.as_str())
    }
}
