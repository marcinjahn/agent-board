//! Where a session that the board starts runs, and the permission mode of its cage.

use std::str::FromStr;

/// The permission modes of a session in a cage, named as agent-cage names them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CageMode {
    #[default]
    Auto,
    Default,
    AcceptEdits,
    Plan,
    DontAsk,
    Bypass,
}

impl CageMode {
    /// Every mode, in the order the page offers them.
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Default,
        Self::AcceptEdits,
        Self::Plan,
        Self::DontAsk,
        Self::Bypass,
    ];

    /// The name agent-cage and the page use for this mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Default => "default",
            Self::AcceptEdits => "accept-edits",
            Self::Plan => "plan",
            Self::DontAsk => "dont-ask",
            Self::Bypass => "bypass",
        }
    }
}

/// The text is not the name of a cage mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("mode must be one of auto, default, accept-edits, plan, dont-ask, bypass")]
pub struct UnknownCageMode;

impl FromStr for CageMode {
    type Err = UnknownCageMode;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str() == text)
            .ok_or(UnknownCageMode)
    }
}

/// Where a started session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartLocation {
    Host,
    Cage(CageMode),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cage_modes_round_trip_through_their_names() {
        for mode in CageMode::ALL {
            assert_eq!(mode.as_str().parse::<CageMode>(), Ok(mode));
        }
        assert_eq!(
            CageMode::ALL.map(CageMode::as_str),
            [
                "auto",
                "default",
                "accept-edits",
                "plan",
                "dont-ask",
                "bypass"
            ]
        );
    }

    #[test]
    fn the_default_cage_mode_is_auto() {
        assert_eq!(CageMode::default(), CageMode::Auto);
    }

    #[test]
    fn an_unknown_cage_mode_names_the_valid_ones() {
        for text in ["", "Auto", "acceptEdits", "yolo", " auto"] {
            let error = text.parse::<CageMode>().unwrap_err();

            assert_eq!(
                error.to_string(),
                format!(
                    "mode must be one of {}",
                    CageMode::ALL.map(CageMode::as_str).join(", ")
                )
            );
        }
    }
}
