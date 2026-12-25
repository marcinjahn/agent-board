//! The TLS of the requests to a push service: which cryptography it uses and whose certificates it
//! trusts. Nothing outside this module names either.

use std::sync::Arc;

use ureq::Error as TransportError;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// The processor lacks an instruction set the cryptography cannot do without.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "push notifications need a processor with the {missing} instructions, which this one has not"
)]
pub(crate) struct TlsUnavailable {
    missing: &'static str,
}

/// TLS that trusts the certificates this system trusts.
pub(super) fn config() -> Result<TlsConfig, TlsUnavailable> {
    // The provider panics at its first use on a processor without one of these.
    require(&[
        ("aes", is_x86_feature_detected!("aes")),
        ("pclmulqdq", is_x86_feature_detected!("pclmulqdq")),
        ("bmi1", is_x86_feature_detected!("bmi1")),
        ("bmi2", is_x86_feature_detected!("bmi2")),
        ("adx", is_x86_feature_detected!("adx")),
        ("avx", is_x86_feature_detected!("avx")),
        ("avx2", is_x86_feature_detected!("avx2")),
    ])?;
    Ok(TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls_graviola::default_provider()))
        .build())
}

/// Whether `error` comes from the TLS of a connection.
pub(super) const fn is_tls_error(error: &TransportError) -> bool {
    matches!(
        error,
        TransportError::Tls(_) | TransportError::Rustls(_) | TransportError::TlsRequired
    )
}

fn require(features: &[(&'static str, bool)]) -> Result<(), TlsUnavailable> {
    match features.iter().find(|(_, present)| !present) {
        Some((missing, _)) => Err(TlsUnavailable { missing }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_instruction_set_is_named() {
        let error = require(&[("aes", true), ("adx", false)]).expect_err("missing");

        assert!(
            error.to_string().contains("the adx instructions"),
            "{error}"
        );
        assert_eq!(require(&[("aes", true)]), Ok(()));
    }
}
