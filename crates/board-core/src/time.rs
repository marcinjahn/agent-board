//! The board's two timestamp formats and the parsing of both.

use jiff::Timestamp;
use jiff::fmt::strtime;

/// Whole-second UTC timestamp, as stored in `updatedAt`, `resolvedAt`, `requestedAt` and `user.at`.
const SECONDS_FORMAT: &str = "%Y-%m-%dT%H:%M:%SZ";

/// Millisecond UTC timestamp, as written to the event log and to log lines.
const MILLIS_FORMAT: &str = "%Y-%m-%dT%H:%M:%S.%3fZ";

#[derive(Debug, thiserror::Error)]
#[error("{input:?} is not an ISO 8601 timestamp with a UTC offset")]
pub struct InvalidTimestamp {
    input: String,
    #[source]
    source: jiff::Error,
}

/// Formats `at` as `YYYY-MM-DDTHH:MM:SSZ`, dropping the fraction of a second.
#[must_use]
pub fn format_seconds(at: Timestamp) -> String {
    format_utc(at, SECONDS_FORMAT)
}

/// Formats `at` as `YYYY-MM-DDTHH:MM:SS.mmmZ`, dropping everything below the millisecond.
#[must_use]
pub fn format_millis(at: Timestamp) -> String {
    format_utc(at, MILLIS_FORMAT)
}

/// Parses either board format, and any other ISO 8601 form with a `Z` or numeric UTC offset.
///
/// # Errors
///
/// Returns [`InvalidTimestamp`] when `text` is not such a timestamp.
pub fn parse(text: &str) -> Result<Timestamp, InvalidTimestamp> {
    text.parse().map_err(|source| InvalidTimestamp {
        input: text.to_owned(),
        source,
    })
}

/// Seconds since the Unix epoch with a fractional part, like Python's `time.time()`.
#[must_use]
pub fn epoch_seconds(at: Timestamp) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "epoch seconds stay far below 2^53"
    )]
    let whole = at.as_second() as f64;
    whole + f64::from(at.subsec_nanosecond()) / 1e9
}

fn format_utc(at: Timestamp, format: &str) -> String {
    strtime::format(format, at).unwrap_or_else(|error| {
        unreachable!("the formats are valid and every timestamp is representable: {error}")
    })
}

/// A [`Timestamp`] field in the millisecond form, for `#[serde(with = "...")]`.
pub mod millis {
    use jiff::Timestamp;
    use serde::{Deserialize, Deserializer, Serializer, de};

    /// # Errors
    ///
    /// Returns the serializer's error.
    pub fn serialize<S: Serializer>(at: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::format_millis(*at))
    }

    /// # Errors
    ///
    /// Returns the deserializer's error, also for a text that is no timestamp.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
        super::parse(&String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// An optional [`Timestamp`] field in the millisecond form, for `#[serde(with = "...")]`.
pub mod optional_millis {
    use jiff::Timestamp;
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

    /// # Errors
    ///
    /// Returns the serializer's error.
    #[expect(clippy::ref_option, reason = "serde passes the field by reference")]
    pub fn serialize<S: Serializer>(
        at: &Option<Timestamp>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        at.map(super::format_millis).serialize(serializer)
    }

    /// # Errors
    ///
    /// Returns the deserializer's error, also for a text that is no timestamp.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Timestamp>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| super::parse(&text).map_err(de::Error::custom))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2025-12-15T07:05:45.123900Z; Python formats it as the expected texts below.
    fn instant() -> Timestamp {
        Timestamp::new(1_765_782_345, 123_900_000).expect("in range")
    }

    #[test]
    fn whole_seconds_drop_the_fraction() {
        assert_eq!(format_seconds(instant()), "2025-12-15T07:05:45Z");
    }

    #[test]
    fn milliseconds_truncate_rather_than_round() {
        assert_eq!(format_millis(instant()), "2025-12-15T07:05:45.123Z");
    }

    #[test]
    fn milliseconds_are_always_written() {
        let on_the_second = Timestamp::new(1_765_782_345, 0).expect("in range");
        assert_eq!(format_millis(on_the_second), "2025-12-15T07:05:45.000Z");
    }

    #[test]
    fn both_formats_parse_back() {
        let seconds = parse("2025-12-15T07:05:45Z").expect("valid");
        assert_eq!(seconds, Timestamp::new(1_765_782_345, 0).expect("in range"));
        let millis = parse("2025-12-15T07:05:45.123Z").expect("valid");
        assert_eq!(
            millis,
            Timestamp::new(1_765_782_345, 123_000_000).expect("in range")
        );
    }

    #[test]
    fn formatted_timestamps_round_trip() {
        assert_eq!(
            parse(&format_millis(instant()))
                .expect("valid")
                .as_millisecond(),
            instant().as_millisecond()
        );
        assert_eq!(
            parse(&format_seconds(instant()))
                .expect("valid")
                .as_second(),
            instant().as_second()
        );
    }

    #[test]
    fn explicit_utc_offsets_parse_like_python_fromisoformat() {
        let expected = parse("2025-12-15T07:05:45Z").expect("valid");
        assert_eq!(parse("2025-12-15T07:05:45+00:00").expect("valid"), expected);
        assert_eq!(parse("2025-12-15T08:05:45+01:00").expect("valid"), expected);
        assert_eq!(
            parse("2025-12-15 07:05:45.000000Z").expect("valid"),
            expected
        );
    }

    #[test]
    fn garbage_is_rejected_with_the_input_in_the_message() {
        let error = parse("yesterday").expect_err("not a timestamp");
        assert!(error.to_string().contains("\"yesterday\""));
        assert!(parse("").is_err());
        assert!(parse("2025-12-15T07:05:45").is_err());
    }

    #[test]
    fn epoch_seconds_keep_the_fraction() {
        assert!((epoch_seconds(instant()) - 1_765_782_345.123_9).abs() < 1e-6);
        assert!((epoch_seconds(Timestamp::UNIX_EPOCH)).abs() < f64::EPSILON);
    }

    #[test]
    fn latency_is_the_difference_of_parsed_timestamps() {
        let start = parse("2025-12-15T07:05:45.000Z").expect("valid");
        let end = parse("2025-12-15T07:05:47.250Z").expect("valid");
        assert!((epoch_seconds(end) - epoch_seconds(start) - 2.25).abs() < 1e-6);
    }
}
