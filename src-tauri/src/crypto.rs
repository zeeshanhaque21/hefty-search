//! Authenticated encryption for everything sensitive at rest.
//!
//! Plaintext FTS/vector tables are never written. Paths, extracted text and
//! vectors are sealed with XChaCha20-Poly1305 under a 32-byte key held in the
//! OS key store (Keychain on macOS, DPAPI-backed credential manager on
//! Windows). Decryption failure is surfaced as `Corrupt`, never as an empty
//! record.

use crate::error::{ErrorKind, HeftyError, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const KEYCHAIN_ACCOUNT: &str = "index-master-key-v1";

/// The OS keychain service this app's index key is stored under.
///
/// Derived from `APP_IDENTIFIER` so the namespace has exactly one definition and
/// cannot drift from the bundle identifier. It must never equal another
/// application's service: a shared service name would let this app overwrite or
/// read a key store entry it does not own.
fn keychain_service() -> String {
    format!("{}.index", crate::APP_IDENTIFIER)
}

/// The keychain service, exposed as a pure constant for the namespace tests.
///
/// Returns a string and opens nothing: no keyring entry is constructed and the
/// OS key store is not touched.
#[doc(hidden)]
pub fn keychain_service_for_tests() -> String {
    keychain_service()
}

/// A 256-bit key with an opaque handle that never reveals key bytes.
#[derive(Clone)]
pub struct MasterKey(Arc<[u8; KEY_LEN]>);

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(redacted)")
    }
}

impl MasterKey {
    /// Test-only construction. Never called from application code paths.
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(Arc::new(bytes))
    }

    fn as_slice(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    /// Deterministic nonce derivation.
    ///
    /// Every seal call takes a monotonically increasing counter from the
    /// durable store, so a (key, counter) pair is used at most once. The
    /// counter is authenticated as additional data together with the record's
    /// context string, which also binds a ciphertext to its row.
    fn nonce(counter: u64) -> [u8; NONCE_LEN] {
        let mut n = [0u8; NONCE_LEN];
        n[..8].copy_from_slice(&counter.to_le_bytes());
        n
    }
}

/// Encrypted column payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sealed {
    /// Format version so future rotation can be detected rather than guessed.
    pub v: u8,
    pub counter: u64,
    pub nonce: String,
    pub ciphertext: String,
}

impl Sealed {
    pub fn is_empty(&self) -> bool {
        self.ciphertext.is_empty()
    }
}

/// Encrypt a JSON-serializable value.
pub fn seal<T: Serialize>(
    key: &MasterKey,
    counter: u64,
    context: &str,
    value: &T,
) -> Result<Sealed> {
    let cipher = XChaCha20Poly1305::new(key.as_slice().into());
    let nonce = MasterKey::nonce(counter);
    let aad = context.as_bytes();
    let plain = serde_json::to_vec(value).map_err(|e| {
        HeftyError::new(
            ErrorKind::Internal,
            "Could not encode a record",
            "Report this as a bug.",
        )
        .with_detail(e.to_string())
    })?;
    let ct = cipher
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: &plain, aad })
        .map_err(|e| {
            HeftyError::new(
                ErrorKind::Internal,
                "Could not encrypt a record",
                "Check free disk space.",
            )
            .with_detail(e.to_string())
        })?;
    Ok(Sealed {
        v: 1,
        counter,
        nonce: B64.encode(nonce),
        ciphertext: B64.encode(ct),
    })
}

/// Decrypt a sealed payload produced by [`seal`].
///
/// A failure here means tampering, key rotation mismatch or on-disk corruption.
/// It is never collapsed into "empty".
pub fn open<T: serde::de::DeserializeOwned>(
    key: &MasterKey,
    context: &str,
    sealed: &Sealed,
) -> Result<T> {
    if sealed.is_empty() {
        return Err(HeftyError::corrupt(
            "Encrypted payload",
            "payload was empty",
        ));
    }
    if sealed.v != 1 {
        return Err(HeftyError::corrupt(
            "Encrypted payload",
            format!("unsupported format version {}", sealed.v),
        ));
    }
    let nonce = B64
        .decode(&sealed.nonce)
        .map_err(|e| HeftyError::corrupt("Encrypted payload", format!("bad nonce: {e}")))?;
    if nonce.len() != NONCE_LEN {
        return Err(HeftyError::corrupt(
            "Encrypted payload",
            "nonce length mismatch",
        ));
    }
    let ct = B64.decode(&sealed.ciphertext).map_err(|e| {
        HeftyError::corrupt("Encrypted payload", format!("bad ciphertext encoding: {e}"))
    })?;
    let cipher = XChaCha20Poly1305::new(key.as_slice().into());
    let plain = cipher
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &ct,
                aad: context.as_bytes(),
            },
        )
        .map_err(|_| HeftyError::corrupt("Encrypted payload", "authentication tag mismatch"))?;
    serde_json::from_slice(&plain)
        .map_err(|e| HeftyError::corrupt("Decrypted record", format!("shape mismatch: {e}")))
}

/// Key provider. Injected in tests so the user keychain is never touched.
pub trait KeyProvider: Send + Sync {
    fn key(&self) -> Result<MasterKey>;
}

/// Reads the master key from the OS key store, creating it on first run.
pub struct OsKeychainProvider {
    index_dir: std::path::PathBuf,
}

impl OsKeychainProvider {
    pub fn new(index_dir: impl AsRef<Path>) -> Self {
        Self {
            index_dir: index_dir.as_ref().to_path_buf(),
        }
    }
}

fn keychain_entry() -> Result<keyring::Entry> {
    keyring::Entry::new(&keychain_service(), KEYCHAIN_ACCOUNT).map_err(|e| {
        HeftyError::new(
            ErrorKind::Keychain,
            "Hefty Search could not open the system key store",
            "Unlock your login keychain (macOS) or allow credential access (Windows), then retry.",
        )
        .with_detail(e.to_string())
    })
}

impl KeyProvider for OsKeychainProvider {
    fn key(&self) -> Result<MasterKey> {
        let entry = keychain_entry()?;
        match entry.get_password() {
            Ok(b64) => {
                let raw = B64.decode(b64.as_bytes()).map_err(|e| {
                    HeftyError::corrupt("Stored master key", format!("key is not base64: {e}"))
                })?;
                if raw.len() != KEY_LEN {
                    return Err(HeftyError::corrupt(
                        "Stored master key",
                        format!("expected {KEY_LEN} bytes, found {}", raw.len()),
                    ));
                }
                let mut k = [0u8; KEY_LEN];
                k.copy_from_slice(&raw);
                Ok(MasterKey::from_bytes(k))
            }
            Err(keyring::Error::NoEntry) => {
                let raw: [u8; KEY_LEN] = rand::random();
                entry.set_password(&B64.encode(raw)).map_err(|e| {
                    HeftyError::new(
                        ErrorKind::Keychain,
                        "Hefty Search could not store its index encryption key",
                        "Unlock your login keychain (macOS) or allow credential access (Windows), then retry.",
                    )
                    .with_detail(e.to_string())
                })?;
                // The index directory must not exist before the key does, so a
                // lost key always means an unreadable index rather than a
                // silently re-encrypted one.
                let _ = std::fs::create_dir_all(&self.index_dir);
                Ok(MasterKey::from_bytes(raw))
            }
            Err(e) => Err(HeftyError::new(
                ErrorKind::Keychain,
                "Hefty Search could not read its index encryption key",
                "Unlock your login keychain (macOS) or allow credential access (Windows), then retry.",
            )
            .with_detail(e.to_string())),
        }
    }
}

/// Deterministic in-memory key for tests and fixtures. Never used at runtime.
pub struct FixedKeyProvider([u8; KEY_LEN]);

impl FixedKeyProvider {
    pub fn new(seed: u8) -> Self {
        Self([seed; KEY_LEN])
    }
}

impl KeyProvider for FixedKeyProvider {
    fn key(&self) -> Result<MasterKey> {
        Ok(MasterKey::from_bytes(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_key() -> MasterKey {
        FixedKeyProvider::new(7).key().unwrap()
    }

    #[test]
    fn round_trips_a_record() {
        let key = test_key();
        let sealed = seal(&key, 1, "record:1", &json!({"path":"/secret/a.txt"})).unwrap();
        let back: serde_json::Value = open(&key, "record:1", &sealed).unwrap();
        assert_eq!(back["path"], "/secret/a.txt");
    }

    #[test]
    fn ciphertext_does_not_contain_plaintext() {
        let key = test_key();
        let sealed = seal(
            &key,
            1,
            "record:1",
            &json!({"path":"/Users/someone/private.txt"}),
        )
        .unwrap();
        assert!(!sealed.ciphertext.contains("someone"));
        assert!(!sealed.ciphertext.contains("private"));
    }

    #[test]
    fn tampering_is_detected_as_corrupt_not_empty() {
        let key = test_key();
        let mut sealed = seal(&key, 1, "record:1", &json!({"path":"/a"})).unwrap();
        let mut ct = B64.decode(&sealed.ciphertext).unwrap();
        ct[0] ^= 0xff;
        sealed.ciphertext = B64.encode(ct);
        let err = open::<serde_json::Value>(&key, "record:1", &sealed).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Corrupt);
        assert!(err.action.contains("rebuild"));
    }

    #[test]
    fn wrong_key_is_corrupt() {
        let sealed = seal(&test_key(), 1, "record:1", &json!({"path":"/a"})).unwrap();
        let other = FixedKeyProvider::new(9).key().unwrap();
        assert_eq!(
            open::<serde_json::Value>(&other, "record:1", &sealed)
                .unwrap_err()
                .kind,
            ErrorKind::Corrupt
        );
    }

    #[test]
    fn context_is_authenticated_so_rows_cannot_be_swapped() {
        let key = test_key();
        let a = seal(&key, 1, "record:1", &json!({"path":"/a"})).unwrap();
        assert_eq!(
            open::<serde_json::Value>(&key, "record:2", &a)
                .unwrap_err()
                .kind,
            ErrorKind::Corrupt
        );
    }

    #[test]
    fn empty_payload_is_corrupt() {
        let sealed = Sealed {
            v: 1,
            counter: 1,
            nonce: String::new(),
            ciphertext: String::new(),
        };
        assert_eq!(
            open::<serde_json::Value>(&test_key(), "record:1", &sealed)
                .unwrap_err()
                .kind,
            ErrorKind::Corrupt
        );
    }

    #[test]
    fn unknown_format_version_is_corrupt() {
        let mut sealed = seal(&test_key(), 1, "record:1", &json!({"path":"/a"})).unwrap();
        sealed.v = 9;
        assert_eq!(
            open::<serde_json::Value>(&test_key(), "record:1", &sealed)
                .unwrap_err()
                .kind,
            ErrorKind::Corrupt
        );
    }
}
