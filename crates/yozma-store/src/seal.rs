//! Dictated text on disk is sealed with AES-256-GCM. The key is kept in Windows Credential Manager
//! by whoever opens the store, so copying the database file alone gives nothing away.
//!
//! Each text is tied to its row: a ciphertext moved to another session or kind does not open.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;

/// Marks a sealed value, so that a half-finished migration can tell what is still to do.
pub(crate) const SEALED_PREFIX: &str = "enc1:";
const NONCE_LENGTH: usize = 12;
const KEY_LENGTH: usize = 32;

/// Deliberately no `Debug`: the key must not reach a log.
#[derive(Clone)]
pub struct TextKey([u8; KEY_LENGTH]);

impl TextKey {
    pub fn generate() -> Self {
        let mut bytes = [0u8; KEY_LENGTH];
        getrandom::fill(&mut bytes).expect("the system has no randomness to give");
        Self(bytes)
    }

    /// For test runs, where a fixed key lets the report after a run read what the run wrote.
    pub const fn from_bytes(bytes: [u8; KEY_LENGTH]) -> Self {
        Self(bytes)
    }

    pub fn encoded(&self) -> String {
        STANDARD_NO_PAD.encode(self.0)
    }

    pub fn from_encoded(text: &str) -> Option<Self> {
        let bytes = STANDARD_NO_PAD.decode(text).ok()?;
        Some(Self(bytes.try_into().ok()?))
    }
}

pub(crate) struct Sealer(Aes256Gcm);

/// What ties a text to its place in the database.
fn binding(session_id: &str, kind: &str) -> Vec<u8> {
    format!("{session_id}\0{kind}").into_bytes()
}

impl Sealer {
    pub(crate) fn new(key: &TextKey) -> Self {
        Self(Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key.0)))
    }

    pub(crate) fn seal(&self, text: &str, session_id: &str, kind: &str) -> String {
        let mut nonce = [0u8; NONCE_LENGTH];
        getrandom::fill(&mut nonce).expect("the system has no randomness to give");
        let aad = binding(session_id, kind);
        let sealed = self
            .0
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: text.as_bytes(), aad: &aad })
            .expect("encrypting a text this short cannot fail");
        let mut stored = nonce.to_vec();
        stored.extend_from_slice(&sealed);
        format!("{SEALED_PREFIX}{}", STANDARD_NO_PAD.encode(stored))
    }

    /// For audio: the same sealing, as bytes. The nonce comes first.
    pub(crate) fn seal_bytes(&self, bytes: &[u8], session_id: &str, kind: &str) -> Vec<u8> {
        let mut nonce = [0u8; NONCE_LENGTH];
        getrandom::fill(&mut nonce).expect("the system has no randomness to give");
        let aad = binding(session_id, kind);
        let sealed = self.0.encrypt(Nonce::from_slice(&nonce), Payload { msg: bytes, aad: &aad }).expect("encrypting cannot fail");
        let mut stored = nonce.to_vec();
        stored.extend_from_slice(&sealed);
        stored
    }

    pub(crate) fn open_bytes(&self, stored: &[u8], session_id: &str, kind: &str) -> Option<Vec<u8>> {
        if stored.len() < NONCE_LENGTH {
            return None;
        }
        let (nonce, sealed) = stored.split_at(NONCE_LENGTH);
        let aad = binding(session_id, kind);
        self.0.decrypt(Nonce::from_slice(nonce), Payload { msg: sealed, aad: &aad }).ok()
    }

    /// `None` for anything that does not open: another key, another row, or damage.
    pub(crate) fn open(&self, stored: &str, session_id: &str, kind: &str) -> Option<String> {
        let bytes = STANDARD_NO_PAD.decode(stored.strip_prefix(SEALED_PREFIX)?).ok()?;
        if bytes.len() < NONCE_LENGTH {
            return None;
        }
        let (nonce, sealed) = bytes.split_at(NONCE_LENGTH);
        let aad = binding(session_id, kind);
        let text = self.0.decrypt(Nonce::from_slice(nonce), Payload { msg: sealed, aad: &aad }).ok()?;
        String::from_utf8(text).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealer() -> Sealer {
        Sealer::new(&TextKey::generate())
    }

    #[test]
    fn a_text_comes_back_as_it_went_in() {
        let sealer = sealer();
        let text = "Oʻzbekiston, Ўзбекистон, Россия 🇺🇿";
        let sealed = sealer.seal(text, "s1", "final");
        assert!(sealed.starts_with(SEALED_PREFIX));
        assert!(!sealed.contains("zbekiston"));
        assert_eq!(sealer.open(&sealed, "s1", "final").as_deref(), Some(text));
    }

    #[test]
    fn the_same_text_never_looks_the_same_twice() {
        let sealer = sealer();
        assert_ne!(sealer.seal("salom", "s1", "final"), sealer.seal("salom", "s1", "final"));
    }

    #[test]
    fn a_text_moved_to_another_row_does_not_open() {
        let sealer = sealer();
        let sealed = sealer.seal("salom", "s1", "final");
        assert_eq!(sealer.open(&sealed, "s2", "final"), None);
        assert_eq!(sealer.open(&sealed, "s1", "raw"), None);
    }

    #[test]
    fn another_key_or_damage_opens_nothing() {
        let sealed = sealer().seal("salom", "s1", "final");
        assert_eq!(sealer().open(&sealed, "s1", "final"), None);

        let sealer = sealer();
        let sealed = sealer.seal("salom", "s1", "final");
        let mut damaged = sealed.into_bytes();
        let last = damaged.len() - 1;
        damaged[last] = if damaged[last] == b'A' { b'B' } else { b'A' };
        assert_eq!(sealer.open(&String::from_utf8(damaged).unwrap(), "s1", "final"), None);
        assert_eq!(sealer.open("enc1:", "s1", "final"), None);
        assert_eq!(sealer.open("salom", "s1", "final"), None, "not sealed at all");
    }

    #[test]
    fn a_key_survives_being_written_down() {
        let key = TextKey::generate();
        let again = TextKey::from_encoded(&key.encoded()).unwrap();
        assert_eq!(again.0, key.0);
        assert!(TextKey::from_encoded("too-short").is_none());
        assert!(TextKey::from_encoded("").is_none());
    }
}
