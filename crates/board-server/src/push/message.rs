//! A push message as the request that carries it: encrypted for one browser and signed as from this
//! board.

use std::fmt;
use std::time::Duration;

use axum::http::header::{AUTHORIZATION, CONTENT_ENCODING};
use axum::http::{HeaderName, HeaderValue, Request, Uri};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::Timestamp;
use serde_json::json;

use super::key::PushKey;
use super::subscriptions::{BrowserKeys, Endpoint};

pub(super) const MAX_BODY_BYTES: usize = 3000;
const MAX_TOPIC_CHARS: usize = 32;
/// A push service refuses a token that is valid for more than 24 hours.
const TOKEN_LIFETIME_SECONDS: i64 = 12 * 60 * 60;

/// Greater than the longest body with its delimiter and tag, as a message must be one record.
const RECORD_SIZE: u32 = 4096;
const RECORD_SIZE_OFFSET: usize = 16;

const TTL: HeaderName = HeaderName::from_static("ttl");
const URGENCY: HeaderName = HeaderName::from_static("urgency");
const TOPIC: HeaderName = HeaderName::from_static("topic");

/// How soon a device should be woken for a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Urgency {
    VeryLow,
    Low,
    Normal,
    High,
}

impl Urgency {
    const fn as_str(self) -> &'static str {
        match self {
            Self::VeryLow => "very-low",
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }
}

/// A name under which a later message replaces an earlier one that is not delivered yet. The push
/// service can read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Topic(String);

impl Topic {
    /// The topic `name`; `None` unless it is 1 to 32 characters of the base64url alphabet.
    pub fn new(name: &str) -> Option<Self> {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        ((1..=MAX_TOPIC_CHARS).contains(&name.len()) && name.bytes().all(allowed))
            .then(|| Self(name.to_owned()))
    }
}

/// What is sent, before it is encrypted.
#[derive(Clone, Copy)]
pub(crate) struct Message<'a> {
    pub body: &'a [u8],
    /// How long the push service keeps the message for a device it cannot reach.
    pub time_to_live: Duration,
    pub urgency: Urgency,
    pub topic: Option<&'a Topic>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum MessageError {
    #[error("the message is longer than {MAX_BODY_BYTES} bytes")]
    TooLong,
    #[error("the message could not be encrypted")]
    Encryption,
    #[error("the message could not be made into a request")]
    Request,
}

/// A request that is ready to be sent. Its address and its headers are secrets.
pub(crate) struct PushRequest(Request<Vec<u8>>);

impl PushRequest {
    /// The request that brings `message` to the browser at `endpoint`, signed with `key` at `now`.
    pub fn new(
        endpoint: &Endpoint,
        browser: &BrowserKeys,
        key: &PushKey,
        message: Message<'_>,
        now: Timestamp,
    ) -> Result<Self, MessageError> {
        let address = endpoint
            .address()
            .parse()
            .map_err(|_| MessageError::Request)?;
        Self::to_address(address, browser, key, message, now)
    }

    /// Like [`PushRequest::new`], to any address: a stand-in is not at a push service.
    pub(super) fn to_address(
        address: Uri,
        browser: &BrowserKeys,
        key: &PushKey,
        message: Message<'_>,
        now: Timestamp,
    ) -> Result<Self, MessageError> {
        let body = encrypt(message.body, browser)?;
        let mut authorization = HeaderValue::from_str(&authorization(&address, key, now)?)
            .map_err(|_| MessageError::Request)?;
        authorization.set_sensitive(true);
        let mut request = Request::post(address)
            .header(TTL, message.time_to_live.as_secs())
            .header(URGENCY, message.urgency.as_str())
            .header(CONTENT_ENCODING, "aes128gcm")
            .header(AUTHORIZATION, authorization);
        if let Some(topic) = message.topic {
            request = request.header(TOPIC, &topic.0);
        }
        request
            .body(body)
            .map(Self)
            .map_err(|_| MessageError::Request)
    }

    pub(crate) fn into_http(self) -> Request<Vec<u8>> {
        self.0
    }
}

impl fmt::Debug for PushRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("PushRequest").finish_non_exhaustive()
    }
}

fn encrypt(body: &[u8], browser: &BrowserKeys) -> Result<Vec<u8>, MessageError> {
    if body.len() > MAX_BODY_BYTES {
        return Err(MessageError::TooLong);
    }
    let mut encrypted = web_push_native::encrypt(body.to_vec(), browser.p256dh(), browser.auth())
        .map_err(|_| MessageError::Encryption)?;
    // The crate names the exact length of the record, but RFC 8291 asks for a greater size. The
    // size takes no part in the encryption of a single record.
    encrypted
        .get_mut(RECORD_SIZE_OFFSET..RECORD_SIZE_OFFSET + size_of::<u32>())
        .ok_or(MessageError::Encryption)?
        .copy_from_slice(&RECORD_SIZE.to_be_bytes());
    Ok(encrypted)
}

/// The board's identification to the push service: a token signed for the origin of `address`.
fn authorization(address: &Uri, key: &PushKey, now: Timestamp) -> Result<String, MessageError> {
    let encoded = |part: serde_json::Value| URL_SAFE_NO_PAD.encode(part.to_string());
    let header = encoded(json!({"typ": "JWT", "alg": "ES256"}));
    let claims = encoded(json!({
        "aud": origin(address).ok_or(MessageError::Request)?,
        "exp": now.as_second() + TOKEN_LIFETIME_SECONDS,
    }));
    let signed = format!("{header}.{claims}");
    let signature = URL_SAFE_NO_PAD.encode(key.sign(signed.as_bytes()));
    Ok(format!("vapid t={signed}.{signature}, k={}", key.public()))
}

/// The origin of `address`, in which the default port of its scheme is not written.
fn origin(address: &Uri) -> Option<String> {
    let scheme = address.scheme_str()?;
    let host = address.host()?;
    Some(match (scheme, address.port_u16()) {
        (_, None) | ("https", Some(443)) | ("http", Some(80)) => format!("{scheme}://{host}"),
        (_, Some(port)) => format!("{scheme}://{host}:{port}"),
    })
}

#[cfg(test)]
pub(super) mod tests {
    use p256::SecretKey;
    use p256::ecdsa::signature::Verifier;
    use p256::ecdsa::{Signature, VerifyingKey};
    use p256::elliptic_curve::sec1::ToSec1Point;
    use serde_json::Value;

    use board_core::private_directory::PrivateDirectory;

    use super::super::key::PushKeyStore;
    use super::*;

    const ENDPOINT: &str = "https://web.push.apple.com/secret-token";
    pub(in crate::push) const AUTH: [u8; 16] = [7; 16];

    /// The example of RFC 8291, section 5 and appendix A.
    mod rfc_example {
        pub const PLAINTEXT: &[u8] = b"When I grow up, I want to be a watermelon";
        pub const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
        pub const RECEIVER_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
        pub const SENDER_PUBLIC: &str = concat!(
            "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIg",
            "Dll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
        );
        pub const SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
        pub const KEYING_MATERIAL: &str = "S4lYMb_L0FxCeq0WhDx813KgSYqU26kOyzWUdsXYyrg";
        pub const BODY: &str = concat!(
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml",
            "mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT",
            "pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN",
        );
    }

    fn decoded(text: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(text).expect("base64url")
    }

    fn now() -> Timestamp {
        Timestamp::from_second(1_000_000).expect("time")
    }

    /// A browser of the tests' own and the keys it gives away.
    pub(in crate::push) fn browser() -> (SecretKey, BrowserKeys) {
        let secret = SecretKey::from_slice(&[5; 32]).expect("key");
        let point = secret.public_key().to_sec1_point(false);
        let keys = BrowserKeys::parse(
            &URL_SAFE_NO_PAD.encode(point.as_bytes()),
            &URL_SAFE_NO_PAD.encode(AUTH),
        )
        .expect("keys");
        (secret, keys)
    }

    fn key() -> PushKey {
        let root = tempfile::tempdir().expect("temporary directory");
        PushKeyStore::new(PrivateDirectory::new(root.path().join("private")))
            .key()
            .expect("key")
    }

    fn message(body: &[u8]) -> Message<'_> {
        Message {
            body,
            time_to_live: Duration::from_secs(300),
            urgency: Urgency::High,
            topic: None,
        }
    }

    pub(in crate::push) fn request_to(address: &str) -> PushRequest {
        let address = address.parse().expect("address");
        PushRequest::to_address(address, &browser().1, &key(), message(b"hello"), now())
            .expect("request")
    }

    fn header(request: &Request<Vec<u8>>, name: &str) -> Option<String> {
        let value = request.headers().get(name)?;
        Some(value.to_str().expect("text").to_owned())
    }

    /// The claims of the token `request` carries, once its signature is verified with the public
    /// key next to it.
    fn verified_claims(request: &Request<Vec<u8>>, public: &str) -> Value {
        let authorization = header(request, "authorization").expect("authorization");
        let (token, named) = authorization
            .strip_prefix("vapid t=")
            .and_then(|rest| rest.split_once(", k="))
            .expect("the vapid form");
        assert_eq!(named, public);
        let (signed, signature) = token.rsplit_once('.').expect("a signature");
        VerifyingKey::from_sec1_bytes(&decoded(public))
            .expect("public key")
            .verify(
                signed.as_bytes(),
                &Signature::from_slice(&decoded(signature)).expect("signature"),
            )
            .expect("verified");
        let (head, claims) = signed.split_once('.').expect("claims");
        assert_eq!(
            serde_json::from_slice::<Value>(&decoded(head)).expect("header"),
            json!({"typ": "JWT", "alg": "ES256"})
        );
        serde_json::from_slice(&decoded(claims)).expect("claims")
    }

    #[test]
    fn the_example_of_the_rfc_is_reproduced_byte_for_byte() {
        let body = ece_native::encrypt(
            decoded(rfc_example::KEYING_MATERIAL),
            decoded(rfc_example::SALT).try_into().expect("a salt"),
            decoded(rfc_example::SENDER_PUBLIC),
            std::iter::once(rfc_example::PLAINTEXT.to_vec()),
            RECORD_SIZE,
        )
        .expect("encrypted");

        assert_eq!(URL_SAFE_NO_PAD.encode(body), rfc_example::BODY);
    }

    #[test]
    fn the_example_of_the_rfc_is_read_with_its_receivers_keys() {
        let receiver =
            SecretKey::from_slice(&decoded(rfc_example::RECEIVER_PRIVATE)).expect("key");
        let auth = decoded(rfc_example::AUTH).try_into().expect("a secret");

        let text = web_push_native::decrypt(decoded(rfc_example::BODY), &receiver, &auth);

        assert_eq!(text.expect("decrypted"), rfc_example::PLAINTEXT);
    }

    #[test]
    fn only_the_browser_reads_the_message() {
        let (secret, keys) = browser();
        for length in [0, 1, 41, MAX_BODY_BYTES] {
            let text = vec![b'x'; length];

            let body = encrypt(&text, &keys).expect("encrypted");

            assert_eq!(body[16..20], RECORD_SIZE.to_be_bytes());
            assert_eq!(
                web_push_native::decrypt(body.clone(), &secret, &AUTH).expect("decrypted"),
                text
            );
            assert!(web_push_native::decrypt(body, &secret, &[8; 16]).is_err());
        }
    }

    #[test]
    fn the_same_text_is_never_encrypted_alike() {
        let (_, keys) = browser();

        assert_ne!(encrypt(b"hello", &keys), encrypt(b"hello", &keys));
    }

    #[test]
    fn a_body_over_the_limit_is_refused() {
        let (_, keys) = browser();

        assert_eq!(
            encrypt(&[b'x'; MAX_BODY_BYTES + 1], &keys),
            Err(MessageError::TooLong)
        );
    }

    #[test]
    fn the_request_names_how_the_message_is_kept_and_delivered() {
        let endpoint = Endpoint::parse(ENDPOINT).expect("endpoint");
        let (secret, keys) = browser();
        let topic = Topic::new("session_1-a").expect("topic");
        let sent = Message {
            topic: Some(&topic),
            ..message(b"hello")
        };

        let request = PushRequest::new(&endpoint, &keys, &key(), sent, now())
            .expect("request")
            .into_http();

        assert_eq!(request.method(), "POST");
        assert_eq!(request.uri(), ENDPOINT);
        for (name, value) in [
            ("ttl", "300"),
            ("urgency", "high"),
            ("topic", "session_1-a"),
            ("content-encoding", "aes128gcm"),
        ] {
            assert_eq!(header(&request, name).as_deref(), Some(value), "{name}");
        }
        let text = web_push_native::decrypt(request.into_body(), &secret, &AUTH);
        assert_eq!(text.expect("decrypted"), b"hello");
    }

    #[test]
    fn a_message_without_a_topic_names_none() {
        let request = request_to(ENDPOINT).into_http();

        assert_eq!(header(&request, "topic"), None);
    }

    #[test]
    fn the_token_is_for_the_origin_of_the_address_and_names_no_contact() {
        let key = key();
        let (_, keys) = browser();
        for (address, audience) in [
            (ENDPOINT, "https://web.push.apple.com"),
            ("https://board.lan:8443/a?b=c", "https://board.lan:8443"),
            ("https://board.lan:443/a", "https://board.lan"),
        ] {
            let request = PushRequest::to_address(
                address.parse().expect("address"),
                &keys,
                &key,
                message(b"hello"),
                now(),
            )
            .expect("request")
            .into_http();

            assert_eq!(
                verified_claims(&request, &key.public()),
                json!({"aud": audience, "exp": 1_000_000 + 12 * 60 * 60})
            );
        }
    }

    #[test]
    fn a_topic_is_at_most_32_characters_of_base64url() {
        assert!(Topic::new(&"a".repeat(32)).is_some());
        for refused in ["", "a b", "a.b", "a\r\nb", "ż", &"a".repeat(33)] {
            assert_eq!(Topic::new(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn debug_output_shows_neither_address_nor_token() {
        assert_eq!(
            format!("{:?}", request_to(ENDPOINT)),
            "PushRequest { .. }"
        );
    }
}
