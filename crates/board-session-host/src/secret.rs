//! The secrets that programs show the board server, and the digests by which it knows them.

use std::fmt;
use std::marker::PhantomData;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

const SECRET_BYTES: usize = 32;
const DIGEST_BYTES: usize = 32;

/// What a [`Secret`] is for, which its prefix tells whoever is shown it.
pub trait Purpose {
    const PREFIX: &'static str;
}

/// The [`Purpose`] of a [`SessionKey`].
#[derive(Debug)]
pub enum Session {}

impl Purpose for Session {
    const PREFIX: &'static str = "abs_";
}

/// The secret by which a program shows that it was started by one session host. Each launch makes a
/// new one, which only the program and what it runs are given.
pub type SessionKey = Secret<Session>;

/// The [`Purpose`] of a [`DeviceToken`].
#[derive(Debug)]
pub enum Device {}

impl Purpose for Device {
    const PREFIX: &'static str = "abd_";
}

/// The secret by which a paired device is known. It is made when the device is paired.
pub type DeviceToken = Secret<Device>;

/// The [`Purpose`] of a [`TerminalTicket`].
#[derive(Debug)]
pub enum TerminalOpening {}

impl Purpose for TerminalOpening {
    const PREFIX: &'static str = "abt_";
}

/// The secret with which a paired device opens one terminal once: a browser gives a page no other
/// place than the address to put a secret when it opens a WebSocket.
pub type TerminalTicket = Secret<TerminalOpening>;

/// A secret as it is written: the prefix of its purpose, and random bytes in base64url without
/// padding. No formatting shows it.
pub struct Secret<P> {
    text: String,
    purpose: PhantomData<P>,
}

impl<P: Purpose> Secret<P> {
    /// A new secret.
    ///
    /// # Errors
    ///
    /// Fails when the system gives no random bytes.
    pub fn random() -> Result<Self, getrandom::Error> {
        let mut bytes = [0; SECRET_BYTES];
        getrandom::fill(&mut bytes)?;
        Ok(Self::of(format!(
            "{}{}",
            P::PREFIX,
            URL_SAFE_NO_PAD.encode(bytes)
        )))
    }

    /// The secret that `text` shows; `None` when it has not the prefix of the purpose. A text that
    /// goes on in another form than a secret's is one that nobody was given.
    #[must_use]
    pub fn shown(text: &str) -> Option<Self> {
        text.starts_with(P::PREFIX)
            .then(|| Self::of(text.to_owned()))
    }

    fn of(text: String) -> Self {
        Self {
            text,
            purpose: PhantomData,
        }
    }

    /// The secret itself, to hand it to whom it is for.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn digest(&self) -> SecretDigest {
        SecretDigest(Sha256::digest(self.text.as_bytes()).into())
    }
}

impl<P: Purpose> fmt::Debug for Secret<P> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Secret({}..)", P::PREFIX)
    }
}

/// The SHA-256 digest of a [`Secret`], which is written as base64url without padding. It does not
/// give the secret away, but its `Debug` form leaves it out all the same: a log has no use for it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SecretDigest([u8; DIGEST_BYTES]);

#[derive(Debug, thiserror::Error)]
#[error("a digest is {DIGEST_BYTES} bytes in base64url without padding")]
pub struct InvalidDigest;

impl TryFrom<String> for SecretDigest {
    type Error = InvalidDigest;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        URL_SAFE_NO_PAD
            .decode(text)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .map(Self)
            .ok_or(InvalidDigest)
    }
}

impl From<SecretDigest> for String {
    fn from(digest: SecretDigest) -> Self {
        URL_SAFE_NO_PAD.encode(digest.0)
    }
}

impl fmt::Debug for SecretDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretDigest(..)")
    }
}

#[cfg(test)]
mod session_key_tests {
    use super::*;

    #[test]
    fn a_session_key_is_its_prefix_and_32_bytes_in_base64url() {
        let key = SessionKey::random().unwrap();

        let encoded = key.expose().strip_prefix("abs_");
        let bytes = encoded.and_then(|encoded| URL_SAFE_NO_PAD.decode(encoded).ok());
        assert_eq!(bytes.map(|bytes| bytes.len()), Some(32));
    }

    #[test]
    fn two_session_keys_differ_and_so_do_their_digests() {
        let one = SessionKey::random().unwrap();
        let other = SessionKey::random().unwrap();

        // Not `assert_ne!`, which would print the keys.
        let same = one.expose() == other.expose();
        assert!(!same);
        assert_ne!(one.digest(), other.digest());
    }

    #[test]
    fn a_shown_session_key_has_the_digest_of_the_one_that_was_made() {
        let key = SessionKey::random().unwrap();

        let shown = SessionKey::shown(key.expose()).unwrap();

        assert_eq!(shown.digest(), key.digest());
    }

    #[test]
    fn a_text_without_the_prefix_is_no_session_key() {
        for text in ["", "abs", "abd_AAAA", "ABS_AAAA", " abs_AAAA"] {
            assert!(SessionKey::shown(text).is_none(), "{text:?}");
        }
    }

    #[test]
    fn the_digest_is_the_sha_256_of_the_whole_text() {
        let key = SessionKey::shown("abs_example").unwrap();

        let expected: [u8; 32] = Sha256::digest(b"abs_example").into();
        assert_eq!(key.digest(), SecretDigest(expected));
    }

    #[test]
    fn a_digest_is_read_as_it_was_written_and_in_no_other_length() {
        let digest = SessionKey::shown("abs_example").unwrap().digest();

        let written = serde_json::to_string(&digest).unwrap();

        assert_eq!(
            serde_json::from_str::<SecretDigest>(&written).unwrap(),
            digest
        );
        for other in [r#""""#, r#""AAAA""#, r#""not base64url!""#, "7"] {
            assert!(serde_json::from_str::<SecretDigest>(other).is_err());
        }
    }

    #[test]
    fn no_debug_form_shows_a_session_key_or_its_digest() {
        let key = SessionKey::shown("abs_example").unwrap();
        let digest = key.digest();

        assert_eq!(format!("{key:?}"), "Secret(abs_..)");
        assert_eq!(format!("{digest:?}"), "SecretDigest(..)");
    }
}

#[cfg(test)]
mod paired_device_tests {
    use super::*;

    #[test]
    fn a_device_token_and_a_terminal_ticket_are_32_random_bytes_behind_their_prefix() {
        let token = DeviceToken::random().unwrap();
        let ticket = TerminalTicket::random().unwrap();

        for (text, prefix) in [(token.expose(), "abd_"), (ticket.expose(), "abt_")] {
            let bytes = text
                .strip_prefix(prefix)
                .and_then(|encoded| URL_SAFE_NO_PAD.decode(encoded).ok());
            assert_eq!(bytes.map(|bytes| bytes.len()), Some(32), "{prefix}");
        }
    }

    #[test]
    fn no_secret_is_read_as_one_for_another_purpose() {
        assert!(DeviceToken::shown("abd_example").is_some());
        assert!(DeviceToken::shown("abs_example").is_none());
        assert!(DeviceToken::shown("abt_example").is_none());
        assert!(TerminalTicket::shown("abt_example").is_some());
        assert!(TerminalTicket::shown("abd_example").is_none());
        assert!(SessionKey::shown("abd_example").is_none());
    }

    #[test]
    fn no_debug_form_shows_a_device_token_or_a_terminal_ticket() {
        let token = DeviceToken::shown("abd_example").unwrap();
        let ticket = TerminalTicket::shown("abt_example").unwrap();

        assert_eq!(format!("{token:?}"), "Secret(abd_..)");
        assert_eq!(format!("{ticket:?}"), "Secret(abt_..)");
    }
}
