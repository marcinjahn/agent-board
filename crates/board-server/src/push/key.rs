//! The key pair the board signs its pushes with. A browser binds its subscription to the public
//! half, so the pair is made once and kept: another one would end every subscription.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};
use p256::SecretKey;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "push-key.json";
const FORMAT_VERSION: u64 = 1;
const PRIVATE_KEY_BYTES: usize = 32;

#[derive(Debug, thiserror::Error)]
pub(crate) enum PushKeyError {
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    /// The parser's own message is not kept: it can quote what the file holds.
    #[error(
        "{} is not a push key this board can read (line {line}, column {column}); it is left as \
         it is",
        path.display()
    )]
    Unreadable {
        path: PathBuf,
        line: usize,
        column: usize,
    },
    #[error("{} holds {reason}; it is left as it is", path.display())]
    Refused { path: PathBuf, reason: &'static str },
    #[error("cannot make the push key: {0}")]
    Random(#[from] getrandom::Error),
    #[error("cannot write the push key: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// The key pair. Its private half leaves it only for the key's file.
#[derive(Clone)]
pub(crate) struct PushKey(SigningKey);

impl PushKey {
    fn random() -> Result<Self, getrandom::Error> {
        loop {
            let mut bytes = [0; PRIVATE_KEY_BYTES];
            getrandom::fill(&mut bytes)?;
            // A few values are no key of the curve; drawing again keeps the others equally likely.
            if let Some(key) = Self::from_private_bytes(&bytes) {
                return Ok(key);
            }
        }
    }

    fn from_private_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != PRIVATE_KEY_BYTES {
            return None;
        }
        let secret = SecretKey::from_slice(bytes).ok()?;
        Some(Self(SigningKey::from(&secret)))
    }

    /// The public half as a browser takes it for `applicationServerKey`: the uncompressed point in
    /// base64url without padding.
    pub fn public(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0.verifying_key().to_sec1_point(false).as_bytes())
    }

    /// The ES256 signature of `content`, in the form a JSON web token carries.
    pub(super) fn sign(&self, content: &[u8]) -> Vec<u8> {
        let signature: Signature = self.0.sign(content);
        signature.to_bytes().to_vec()
    }
}

impl fmt::Debug for PushKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("PushKey").finish_non_exhaustive()
    }
}

/// The key pair in the private directory, made there when it is first asked for.
#[derive(Debug)]
pub(crate) struct PushKeyStore {
    directory: PrivateDirectory,
    /// Held while the key is read or made, so that two first uses cannot make two.
    held: Mutex<Option<PushKey>>,
}

impl PushKeyStore {
    /// Touches nothing on disk.
    pub const fn new(directory: PrivateDirectory) -> Self {
        Self {
            directory,
            held: Mutex::new(None),
        }
    }

    /// The key pair, which is made and written if there is none. The first call blocks on the disk.
    pub fn key(&self) -> Result<PushKey, PushKeyError> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(key) = &*held {
            return Ok(key.clone());
        }
        let key = match self.directory.read(FILE_NAME)? {
            Some(content) => self.decode(&content)?,
            None => self.make()?,
        };
        Ok(held.insert(key).clone())
    }

    fn make(&self) -> Result<PushKey, PushKeyError> {
        let key = PushKey::random()?;
        let content = serde_json::to_vec_pretty(&StoredKey {
            version: FORMAT_VERSION,
            private_key: URL_SAFE_NO_PAD.encode(key.0.to_bytes()),
        })?;
        self.directory.write(FILE_NAME, &content)?;
        Ok(key)
    }

    fn decode(&self, content: &[u8]) -> Result<PushKey, PushKeyError> {
        let path = || self.directory.path().join(FILE_NAME);
        let stored: StoredKey =
            serde_json::from_slice(content).map_err(|error| PushKeyError::Unreadable {
                path: path(),
                line: error.line(),
                column: error.column(),
            })?;
        let refused = |reason| PushKeyError::Refused {
            path: path(),
            reason,
        };
        if stored.version != FORMAT_VERSION {
            return Err(refused("a format version this board does not read"));
        }
        URL_SAFE_NO_PAD
            .decode(&stored.private_key)
            .ok()
            .and_then(|bytes| PushKey::from_private_bytes(&bytes))
            .ok_or_else(|| refused("a private key that is none"))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredKey {
    version: u64,
    private_key: String,
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    use tempfile::TempDir;

    use super::*;

    fn private() -> (TempDir, PrivateDirectory) {
        let root = tempfile::tempdir().expect("temporary directory");
        let directory = PrivateDirectory::new(root.path().join("private"));
        (root, directory)
    }

    fn stored(directory: &PrivateDirectory) -> Vec<u8> {
        directory.read(FILE_NAME).expect("read").expect("a file")
    }

    #[test]
    fn the_key_is_made_once_for_the_user_alone_and_read_again_as_the_same() {
        let (_root, directory) = private();
        let store = PushKeyStore::new(directory.clone());
        assert!(!directory.path().exists());

        let made = store.key().expect("made").public();
        let content = stored(&directory);
        let again = store.key().expect("held").public();
        let reopened = PushKeyStore::new(directory.clone()).key().expect("read");

        assert_eq!(again, made);
        assert_eq!(reopened.public(), made);
        assert_eq!(stored(&directory), content);
        let file = fs::metadata(directory.path().join(FILE_NAME)).expect("metadata");
        assert_eq!(file.mode() & 0o7777, 0o600);
    }

    #[test]
    fn first_uses_at_the_same_time_get_the_same_key() {
        let (_root, directory) = private();
        let store = PushKeyStore::new(directory);

        let keys: Vec<String> = std::thread::scope(|scope| {
            let uses: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| store.key().expect("a key").public()))
                .collect();
            uses.into_iter()
                .map(|each| each.join().expect("joined"))
                .collect()
        });

        assert!(keys.iter().all(|key| *key == keys[0]));
    }

    #[test]
    fn the_public_half_is_an_uncompressed_point_in_base64url() {
        let public = PushKey::random().expect("made").public();

        let point = URL_SAFE_NO_PAD.decode(public).expect("base64url");

        assert_eq!((point.len(), point[0]), (65, 4));
    }

    #[test]
    fn a_file_that_holds_no_key_is_an_error_without_its_content_and_stays() {
        let zero = URL_SAFE_NO_PAD.encode([0; PRIVATE_KEY_BYTES]);
        let short = URL_SAFE_NO_PAD.encode([7; PRIVATE_KEY_BYTES - 1]);
        let files = [
            "\"secret-text\"".to_owned(),
            String::new(),
            r#"{"version": 1, "privateKey": "secret-text"}"#.to_owned(),
            r#"{"version": 1, "privateKey": 5, "secret-text": 1}"#.to_owned(),
            r#"{"version": 2, "privateKey": "secret-text"}"#.to_owned(),
            format!(r#"{{"version": 1, "privateKey": "{zero}"}}"#),
            format!(r#"{{"version": 1, "privateKey": "{short}"}}"#),
        ];
        for file in files {
            let (_root, directory) = private();
            directory
                .write(FILE_NAME, file.as_bytes())
                .expect("written");

            let error = PushKeyStore::new(directory.clone())
                .key()
                .expect_err("refused");

            for text in [error.to_string(), format!("{error:?}")] {
                assert!(text.contains(FILE_NAME), "{text}");
                for secret in ["secret-text", &zero, &short] {
                    assert!(!text.contains(secret), "{text}");
                }
            }
            assert_eq!(stored(&directory), file.as_bytes());
        }
    }

    #[test]
    fn debug_output_shows_no_key() {
        let (_root, directory) = private();
        let store = PushKeyStore::new(directory);
        let key = store.key().expect("made");

        assert_eq!(format!("{key:?}"), "PushKey { .. }");
        assert!(format!("{store:?}").contains("Some(PushKey { .. })"));
    }
}
