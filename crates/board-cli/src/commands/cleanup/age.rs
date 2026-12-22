//! The age given to `cleanup --older-than`.

use std::str::FromStr;
use std::time::Duration;

const SECONDS_PER_HOUR: u64 = 60 * 60;
const SECONDS_PER_DAY: u64 = 24 * SECONDS_PER_HOUR;

/// A whole number of days or hours, written as `7d` or `36h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Age(Duration);

/// A text that is not an [`Age`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an age is a whole number of days or hours, such as 7d or 36h")]
pub struct InvalidAge;

impl Age {
    #[must_use]
    pub const fn duration(self) -> Duration {
        self.0
    }
}

impl FromStr for Age {
    type Err = InvalidAge;

    fn from_str(text: &str) -> Result<Self, InvalidAge> {
        let (number, unit) = text
            .strip_suffix('d')
            .map(|number| (number, SECONDS_PER_DAY))
            .or_else(|| {
                text.strip_suffix('h')
                    .map(|number| (number, SECONDS_PER_HOUR))
            })
            .ok_or(InvalidAge)?;
        // `u64::from_str` takes a leading `+`.
        if !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(InvalidAge);
        }
        number
            .parse::<u64>()
            .ok()
            .and_then(|number| number.checked_mul(unit))
            .map(|seconds| Self(Duration::from_secs(seconds)))
            .ok_or(InvalidAge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_hours_are_ages() {
        for (text, seconds) in [("7d", 604_800), ("36h", 129_600), ("0d", 0), ("0h", 0)] {
            assert_eq!(
                text.parse::<Age>().map(Age::duration),
                Ok(Duration::from_secs(seconds)),
                "{text}"
            );
        }
    }

    #[test]
    fn anything_else_is_not_an_age() {
        for text in [
            "7",
            "d",
            "h",
            "-1d",
            "+1d",
            "1.5d",
            "7w",
            "7D",
            "7 d",
            " 7d",
            "",
            "99999999999999999999d",
            "213503982334602d",
            "5124095576030432h",
        ] {
            assert_eq!(text.parse::<Age>(), Err(InvalidAge), "{text:?}");
        }
    }
}
