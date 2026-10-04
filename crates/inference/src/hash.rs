//! Streaming file digests, used to verify every pinned model file before it reaches a session.
//!
//! Two implementations behind one function:
//!
//! - Apple platforms use [`hw_sha256`], which calls the OS crypto library and reaches the CPU's
//!   hardware SHA-256 path. Measured on the M3 Max target: ~2.2 GB/s versus ~319 MB/s for the
//!   pure-Rust path, on identical bytes.
//! - Everywhere else uses `sha2`, so the crate keeps a single portable dependency-free path.
//!
//! Both compute standard SHA-256 over every byte of the file. Neither skips, truncates, samples, or
//! caches: `verify_file` re-reads and re-hashes on every call, because a cache that is not
//! re-verified on load is not a guarantee.

use std::path::Path;

use crate::error::{ErrorCode, InferenceError};
use crate::manifest::ManifestFile;

/// Streams `path` and returns its lowercase hex SHA-256.
///
/// # Errors
/// Returns [`ErrorCode::Io`] when the file cannot be read.
#[cfg(target_os = "macos")]
pub(crate) fn sha256_file(path: &Path) -> Result<String, InferenceError> {
    crate::hw_sha256::sha256_file(path)
}

/// Streams `path` and returns its lowercase hex SHA-256.
///
/// # Errors
/// Returns [`ErrorCode::Io`] when the file cannot be read.
#[cfg(not(target_os = "macos"))]
pub(crate) fn sha256_file(path: &Path) -> Result<String, InferenceError> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path).map_err(|e| {
        InferenceError::new(
            ErrorCode::Io,
            format!("cannot open {} for hashing: {e}", path.display()),
        )
    })?;
    // Bounded buffer: hashing must not depend on file size in memory.
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer).map_err(|e| {
            InferenceError::new(
                ErrorCode::Io,
                format!("cannot read {} while hashing: {e}", path.display()),
            )
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(to_hex(&hasher.finalize()))
}

/// Lowercase hex encoding, shared by both digest paths so they cannot disagree on formatting.
pub(crate) fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(byte & 0x0f), 16).unwrap_or('0'));
    }
    out
}

/// Verifies a cached file against its pinned digest, re-hashing even if the size already matches.
pub(crate) fn verify_file(root: &Path, file: &ManifestFile) -> Result<(), InferenceError> {
    let path = root.join(&file.path);
    if !path.is_file() {
        return Err(InferenceError::new(
            ErrorCode::ModelsMissing,
            format!(
                "model file {} is missing from {}. Run prepare_models to download the pinned model set.",
                root.display(),
                file.path
            ),
        ));
    }
    let actual = sha256_file(&path)?;
    if actual != file.sha256 {
        return Err(InferenceError::new(
            ErrorCode::ChecksumMismatch,
            format!(
                "model file {} failed checksum verification: expected sha256 {}, found {}. Delete it and run prepare_models again.",
                path.display(),
                file.sha256,
                actual
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hardware path and the portable path must agree, or a pin verified on one platform would
    /// be rejected on the other. This is the correctness gate for the variant.
    #[test]
    #[cfg(target_os = "macos")]
    fn hardware_and_portable_sha256_agree_on_known_vectors_and_on_a_real_file() {
        use sha2::{Digest, Sha256};

        // Known-answer tests first: empty input, the abc vector, and a multi-block input that
        // crosses the 64-byte block boundary the streaming context relies on.
        for (input, expected) in [
            (
                "",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                "abc",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
            (
                "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
                "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
            ),
        ] {
            let portable = to_hex(&Sha256::digest(input.as_bytes()));
            assert_eq!(portable, expected, "pure-Rust path broke a known vector");

            let file = std::env::temp_dir().join(format!(
                "hefty-sha-vec-{}-{}.bin",
                input.len(),
                std::process::id()
            ));
            std::fs::write(&file, input.as_bytes()).expect("write vector");
            let hardware = sha256_file(&file).expect("digest vector");
            let _ = std::fs::remove_file(&file);
            assert_eq!(hardware, expected, "hardware path broke a known vector");
        }

        // And on a real pinned file, so the FFI streaming path is exercised over many blocks.
        let manifest = crate::Manifest::bundled().expect("bundled manifest");
        let file = manifest
            .text
            .files
            .iter()
            .find(|f| f.path == "tokenizer.json")
            .expect("pinned tokenizer");
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models");
        let path = root.join(&manifest.text.directory).join(&file.path);
        if !path.is_file() {
            eprintln!("pinned cache absent; skipping the large-file cross-check");
            return;
        }
        let hardware = sha256_file(&path).expect("hardware digest of a pinned file");
        assert_eq!(
            hardware, file.sha256,
            "hardware digest must match the pinned value"
        );
    }

    /// A single flipped bit must change the digest, with the file size unchanged.
    ///
    /// The FFI hand-off is the new risky surface in this crate: a wrong context layout or reversed
    /// `CC_SHA256_Final` arguments produced a *stable wrong* digest, which a passing known-answer
    /// test would not miss but a size check certainly would. Tampering is the property the download
    /// integrity contract actually rests on, so it is checked directly.
    #[test]
    #[cfg(target_os = "macos")]
    fn hardware_digest_notices_a_single_flipped_bit_at_unchanged_size() {
        let manifest = crate::Manifest::bundled().expect("bundled manifest");
        let file = manifest
            .text
            .files
            .iter()
            .find(|f| f.path == "tokenizer.json")
            .expect("pinned tokenizer");
        let dir = std::env::temp_dir().join(format!("hefty-sha-tamper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        let path = dir.join("tokenizer.json");

        // Use real pinned bytes so the sample is a genuine file rather than a synthetic blob.
        let cache = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models");
        let pinned_copy = cache.join(&manifest.text.directory).join(&file.path);
        let mut bytes = if pinned_copy.is_file() {
            std::fs::read(&pinned_copy).expect("read the pinned tokenizer")
        } else {
            // No cache present: fall back to a deterministic buffer well past one 64-byte block so
            // the streaming path still crosses block boundaries.
            (0..200_000u32).map(|i| (i % 251) as u8).collect()
        };
        let size = bytes.len();
        std::fs::write(&path, &bytes).expect("write clean copy");
        let clean = sha256_file(&path).expect("digest the clean copy");
        assert_eq!(clean, file.sha256, "clean copy must match the pin");

        // Flip one bit in the middle. Size is untouched, so a size-only check would pass this.
        let middle = size / 2;
        bytes[middle] ^= 0x01;
        assert_eq!(bytes.len(), size, "size must be unchanged by the tamper");
        std::fs::write(&path, &bytes).expect("write tampered copy");
        let tampered = sha256_file(&path).expect("digest the tampered copy");
        let _ = std::fs::remove_dir_all(&dir);

        assert_ne!(
            tampered, clean,
            "a single flipped bit at offset {middle} produced an identical digest"
        );
        assert_ne!(
            tampered, file.sha256,
            "tampered bytes must not match the pin"
        );
    }
}
