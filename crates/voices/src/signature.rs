//! The keys that may sign the official voice list (SEC-003).

use minisign_verify::{PublicKey, Signature};

/// The key in use, then the spare one.
const SHIPPED_KEYS: [&str; 2] = [
    "RWShPMlHCmreYeb5SA0+I2fuWN+XHo/sMq+Dz3iqftR7L8+OKlM4LP0D",
    "RWS1flUHwTLpNNjbit2JQVTahisRJZV+ck8v1v+B0FyFTinVBt5+Ynvk",
];

/// The public keys of which any one may sign the list.
pub(crate) struct TrustedKeys(Vec<PublicKey>);

impl TrustedKeys {
    pub(crate) fn shipped() -> Self {
        Self::from_base64(&SHIPPED_KEYS)
    }

    /// Leaves out a key that is not valid, so nothing can verify against it.
    pub(crate) fn from_base64(keys: &[&str]) -> Self {
        let parsed = keys
            .iter()
            .filter_map(|key| PublicKey::from_base64(key).ok());
        Self(parsed.collect())
    }

    /// The trusted comment of a minisign `signature` of `content`. `None` unless one of these keys
    /// signed both.
    pub(crate) fn trusted_comment(&self, content: &[u8], signature: &[u8]) -> Option<String> {
        let signature = Signature::decode(std::str::from_utf8(signature).ok()?).ok()?;
        self.0
            .iter()
            .any(|key| key.verify(content, &signature, false).is_ok())
            .then(|| signature.trusted_comment().to_owned())
    }

    /// The version of `content`, which the trusted comment gives as `version:N`.
    pub(crate) fn version(&self, content: &[u8], signature: &[u8]) -> Option<u64> {
        self.trusted_comment(content, signature)
            .as_deref()
            .and_then(parse_version)
    }
}

fn parse_version(comment: &str) -> Option<u64> {
    comment
        .strip_prefix("version:")
        .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|digits| digits.parse().ok())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};

    pub(crate) fn key_pair() -> KeyPair {
        KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
    }

    pub(crate) fn trusting(pairs: &[&KeyPair]) -> TrustedKeys {
        let keys: Vec<String> = pairs.iter().map(|pair| pair.pk.to_base64()).collect();
        TrustedKeys::from_base64(&keys.iter().map(String::as_str).collect::<Vec<_>>())
    }

    pub(crate) fn sign(pair: &KeyPair, content: &[u8]) -> Vec<u8> {
        sign_with_comment(pair, content, "version:1")
    }

    pub(crate) fn sign_with_comment(pair: &KeyPair, content: &[u8], comment: &str) -> Vec<u8> {
        minisign::sign(None, &pair.sk, content, Some(comment), None)
            .unwrap()
            .into_string()
            .into_bytes()
    }

    #[test]
    fn both_shipped_keys_are_valid_and_different() {
        assert_eq!(TrustedKeys::shipped().0.len(), 2);
        assert_ne!(SHIPPED_KEYS[0], SHIPPED_KEYS[1]);
    }

    #[test]
    fn either_trusted_key_may_sign() {
        let (used, spare, stranger) = (key_pair(), key_pair(), key_pair());
        let keys = trusting(&[&used, &spare]);
        assert_eq!(keys.version(b"list", &sign(&used, b"list")), Some(1));
        assert_eq!(keys.version(b"list", &sign(&spare, b"list")), Some(1));
        assert_eq!(keys.version(b"list", &sign(&stranger, b"list")), None);
    }

    #[test]
    fn a_post_quantum_key_works_too() {
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::SlhDsa).unwrap();
        let signature = sign(&pair, b"list");
        assert!(signature.len() <= crate::source::MAX_SIGNATURE_BYTES);
        assert_eq!(trusting(&[&pair]).version(b"list", &signature), Some(1));
    }

    #[test]
    fn the_version_is_the_whole_trusted_comment() {
        let pair = key_pair();
        let keys = trusting(&[&pair]);
        let version = |comment| keys.version(b"list", &sign_with_comment(&pair, b"list", comment));
        assert_eq!(version("version:0"), Some(0));
        assert_eq!(version("version:20261219093000"), Some(20_261_219_093_000));
        assert_eq!(version("version:18446744073709551615"), Some(u64::MAX));
        for comment in [
            "",
            "list",
            "version:",
            "version:+1",
            "version:-1",
            "version: 1",
            "version:1 x",
            "version:1.5",
            "x version:1",
            "version:18446744073709551616",
        ] {
            assert_eq!(version(comment), None, "{comment:?}");
        }
    }

    #[test]
    fn changed_content_or_a_changed_comment_is_refused() {
        let pair = key_pair();
        let (keys, signature) = (trusting(&[&pair]), sign(&pair, b"list"));
        assert_eq!(keys.version(b"lisT", &signature), None);
        let text = String::from_utf8(signature).unwrap();
        let renumbered = text.replace("version:1", "version:2");
        assert_ne!(renumbered, text);
        assert_eq!(keys.version(b"list", renumbered.as_bytes()), None);
    }

    #[test]
    fn text_that_is_no_signature_is_refused() {
        let pair = key_pair();
        let keys = trusting(&[&pair]);
        for text in [&b""[..], b"x", b"\xff\xfe", b"untrusted comment: x\nAAAA\n"] {
            assert_eq!(keys.version(b"list", text), None);
        }
        let no_keys = TrustedKeys::from_base64(&["not a key"]);
        assert_eq!(no_keys.version(b"list", &sign(&pair, b"list")), None);
    }
}
