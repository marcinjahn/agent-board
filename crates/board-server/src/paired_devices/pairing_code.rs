//! The pairing codes that can be redeemed now. They are kept in memory only.

use std::fmt;
use std::time::{Duration, Instant};

use board_session_host::secret::SecretDigest;

use super::PairingError;

pub(super) const LIFE: Duration = Duration::from_mins(10);
/// The most codes that are live at once. Each more is one more that a guess can hit.
pub(super) const MAX_LIVE: usize = 5;
/// The wrong tries after which every live code ends. A code is short, so it must not be guessed at
/// for long.
pub(super) const MAX_WRONG_TRIES: u32 = 10;

const CHARS: usize = 8;
/// Digits and capital letters without those that look like another: `0` and `O`, `1`, `I` and `L`.
const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
/// The random bytes from here on are passed over, as they would make some characters likelier.
const UNIFORM_BYTES: usize = 256 - 256 % ALPHABET.len();

/// A pairing code. Only [`PairingCode::expose`] shows it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PairingCode(String);

impl PairingCode {
    fn random() -> Result<Self, getrandom::Error> {
        let mut code = String::with_capacity(CHARS);
        while code.len() < CHARS {
            let mut bytes = [0; CHARS];
            getrandom::fill(&mut bytes)?;
            let missing = CHARS - code.len();
            code.extend(
                bytes
                    .into_iter()
                    .map(usize::from)
                    .filter(|&byte| byte < UNIFORM_BYTES)
                    .map(|byte| char::from(ALPHABET[byte % ALPHABET.len()]))
                    .take(missing),
            );
        }
        Ok(Self(code))
    }

    /// The code that `text` shows, in either case and with whatever separators.
    fn shown(text: &str) -> Self {
        Self(
            text.chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|letter| letter.to_ascii_uppercase())
                .collect(),
        )
    }

    /// The code as it is told to the user, in two halves that are easier to copy.
    pub fn expose(&self) -> String {
        let (first, second) = self.0.split_at(CHARS / 2);
        format!("{first}-{second}")
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PairingCode(..)")
    }
}

/// Who made a pairing code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Maker {
    Owner,
    /// A paired device, by the digest of its token. Its codes end with it.
    Device(SecretDigest),
}

struct LiveCode {
    code: PairingCode,
    /// The name its maker gave the device to come.
    name: Option<String>,
    maker: Maker,
    made: Instant,
}

/// The code that a text showed, and the name its maker gave the device.
pub(super) struct Matched {
    pub code: PairingCode,
    pub name: Option<String>,
}

#[derive(Default)]
pub(super) struct PairingCodes {
    live: Vec<LiveCode>,
    /// Counted over all codes, as a wrong try is for none of them. It starts over once no code is
    /// left that could be guessed.
    wrong_tries: u32,
}

impl PairingCodes {
    pub fn make(
        &mut self,
        name: Option<String>,
        maker: Maker,
        now: Instant,
    ) -> Result<PairingCode, PairingError> {
        self.end_expired(now);
        if self.live.len() >= MAX_LIVE {
            return Err(PairingError::TooManyCodes);
        }
        let code = PairingCode::random()?;
        self.live.push(LiveCode {
            code: code.clone(),
            name,
            maker,
            made: now,
        });
        Ok(code)
    }

    /// The live code that `text` shows, which stays live. A text that shows none is a wrong try
    /// while there are live codes, and too many of those end them all.
    pub fn find(&mut self, text: &str, now: Instant) -> Result<Matched, PairingError> {
        self.end_expired(now);
        let shown = PairingCode::shown(text);
        if let Some(live) = self.live.iter().find(|live| live.code == shown) {
            return Ok(Matched {
                code: live.code.clone(),
                name: live.name.clone(),
            });
        }
        if self.live.is_empty() {
            return Err(PairingError::InvalidCode);
        }
        self.wrong_tries += 1;
        if self.wrong_tries < MAX_WRONG_TRIES {
            return Err(PairingError::InvalidCode);
        }
        self.keep(|_| false);
        Err(PairingError::TooManyWrongTries)
    }

    pub fn spend(&mut self, code: &PairingCode) {
        self.keep(|live| live.code != *code);
    }

    pub fn end_those_of(&mut self, maker: Maker) {
        self.keep(|live| live.maker != maker);
    }

    fn end_expired(&mut self, now: Instant) {
        self.keep(|live| now.saturating_duration_since(live.made) < LIFE);
    }

    fn keep(&mut self, is_kept: impl FnMut(&LiveCode) -> bool) {
        self.live.retain(is_kept);
        if self.live.is_empty() {
            self.wrong_tries = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use board_session_host::secret::DeviceToken;

    use super::*;

    fn is_invalid(found: &Result<Matched, PairingError>) -> bool {
        matches!(found, Err(PairingError::InvalidCode))
    }

    #[test]
    fn a_pairing_code_is_eight_characters_that_do_not_look_alike() {
        for _ in 0..200 {
            let code = PairingCode::random().unwrap();

            assert_eq!(code.0.len(), 8);
            assert!(code.0.bytes().all(|letter| ALPHABET.contains(&letter)));
            assert!(!code.0.contains(['0', 'O', '1', 'I', 'L']));
            assert_eq!(code.expose().len(), 9);
        }
    }

    #[test]
    fn a_pairing_code_is_read_in_either_case_and_with_any_separator() {
        let now = Instant::now();
        let mut codes = PairingCodes::default();
        let code = codes.make(None, Maker::Owner, now).unwrap().expose();
        let bare = code.replace('-', "");

        for text in [
            code.to_lowercase(),
            bare.clone(),
            format!(" {} ", bare.to_lowercase()),
            code.replace('-', " \u{2013} "),
        ] {
            assert!(codes.find(&text, now).is_ok());
        }
    }

    #[test]
    fn a_pairing_code_ends_after_its_time_and_not_before() {
        let start = Instant::now();
        let mut codes = PairingCodes::default();
        let code = codes.make(None, Maker::Owner, start).unwrap().expose();

        assert!(
            codes
                .find(&code, start + LIFE.saturating_sub(Duration::from_secs(1)))
                .is_ok()
        );
        assert!(is_invalid(&codes.find(&code, start + LIFE)));
    }

    #[test]
    fn a_new_pairing_code_ends_none_and_only_so_many_are_live() {
        let start = Instant::now();
        let mut codes = PairingCodes::default();
        let made: Vec<String> = (0..MAX_LIVE)
            .map(|_| codes.make(None, Maker::Owner, start).unwrap().expose())
            .collect();

        assert!(matches!(
            codes.make(None, Maker::Owner, start),
            Err(PairingError::TooManyCodes)
        ));
        assert!(made.iter().all(|code| codes.find(code, start).is_ok()));
        assert!(codes.make(None, Maker::Owner, start + LIFE).is_ok());
    }

    #[test]
    fn ten_wrong_tries_in_all_end_every_pairing_code() {
        let now = Instant::now();
        let mut codes = PairingCodes::default();
        let first = codes.make(None, Maker::Owner, now).unwrap().expose();
        for _ in 1..MAX_WRONG_TRIES {
            assert!(is_invalid(&codes.find("wrong", now)));
        }
        let second = codes.make(None, Maker::Owner, now).unwrap().expose();
        assert!(codes.find(&first, now).is_ok());

        assert!(matches!(
            codes.find("wrong", now),
            Err(PairingError::TooManyWrongTries)
        ));

        for code in [&first, &second] {
            assert!(is_invalid(&codes.find(code, now)));
        }
        let next = codes.make(None, Maker::Owner, now).unwrap().expose();
        assert!(is_invalid(&codes.find("wrong", now)));
        assert!(codes.find(&next, now).is_ok());
    }

    #[test]
    fn the_pairing_codes_of_one_maker_end_alone() {
        let now = Instant::now();
        let device = Maker::Device(DeviceToken::shown("abd_example").unwrap().digest());
        let mut codes = PairingCodes::default();
        let of_owner = codes.make(None, Maker::Owner, now).unwrap().expose();
        let of_device = codes.make(None, device, now).unwrap().expose();

        codes.end_those_of(device);

        assert!(codes.find(&of_owner, now).is_ok());
        assert!(is_invalid(&codes.find(&of_device, now)));
    }

    #[test]
    fn no_debug_form_shows_a_pairing_code() {
        let code = PairingCode::shown("ABCD-EFGH");

        assert_eq!(format!("{code:?}"), "PairingCode(..)");
    }
}
