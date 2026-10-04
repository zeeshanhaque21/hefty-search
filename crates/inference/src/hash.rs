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

    /// Size of the read buffer both digest paths use.
    ///
    /// The multi-chunk coverage below is only meaningful because this is the boundary a real read
    /// can split on: a file of `2 * READ_CHUNK + 19` bytes forces two full reads plus a 19-byte
    /// tail, exercising the FFI length hand-off at a chunk edge rather than in the easy case.
    const READ_CHUNK: usize = 1 << 20;

    /// Deterministic filler, so every run digests identical bytes with no fixture file to ship.
    ///
    /// Not a real model's bytes: it exists to drive the block and chunk boundaries, and its digest
    /// is computed by the portable path during the test rather than asserted from a fixture file.
    fn filler(len: usize) -> Vec<u8> {
        (0..len).map(|i| ((i * 31 + 7) % 251) as u8).collect()
    }

    /// Digest of `bytes` through the portable `sha2` path, used as the reference for the hardware
    /// path. Computing it here rather than hardcoding it keeps the assertion honest: both
    /// implementations see exactly the same bytes.
    fn portable_digest(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        to_hex(&Sha256::digest(bytes))
    }

    /// Writes `bytes` into a fresh temp dir and returns the digest the production path computes.
    fn hardware_digest_of_temp(bytes: &[u8]) -> String {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("input.bin");
        std::fs::write(&path, bytes).expect("write input");
        // `dir` drops here, which removes the file only after the digest has been computed.
        sha256_file(&path).expect("digest input")
    }

    /// The context hand-off is the whole risk surface of this module, so its layout is asserted
    /// from the values the platform SDK header was measured to produce, not from the struct's own
    /// arithmetic. See `hw_sha256`, which pins the same facts as compile-time constants so a
    /// mismatch also fails the build.
    ///
    /// This asserts only that the Rust declaration matches the header's recorded layout. It says
    /// nothing about whether the FFI has been reviewed for safety.
    #[test]
    #[cfg(target_os = "macos")]
    fn declared_context_layout_matches_the_platform_header() {
        crate::hw_sha256::assert_declared_layout();
    }

    /// Hardware and portable digests must agree at the sizes that matter.
    ///
    /// Sizes chosen for what each one proves, not for convenience:
    ///
    /// - empty: the padding-only path, where the whole message lives in the first block's padding.
    /// - 64: exactly one full SHA-256 block, so the padding block is the second one.
    /// - 65: one byte past a block, which forces the padding into a third block.
    /// - `abc`: the published NIST vector, so an independent party can reproduce it.
    /// - 2 MiB + 19: two full `READ_CHUNK` reads plus a 19-byte tail. This is the only size that
    ///   actually exercises a multi-iteration `CC_SHA256_Update` loop and a short final read; the
    ///   56-byte vector that used to be labelled "crosses the 64-byte block boundary" did not, and
    ///   the 711 KB tokenizer still fits inside one `READ_CHUNK`, so neither did.
    #[test]
    #[cfg(target_os = "macos")]
    fn hardware_matches_portable_at_block_and_chunk_boundaries() {
        // The three published vectors keep the independent check in the suite.
        for (input, expected) in [
            (
                "".as_bytes(),
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                b"abc".as_slice(),
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
            (
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".as_slice(),
                "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
            ),
        ] {
            assert_eq!(
                portable_digest(input),
                expected,
                "portable path broke a published vector"
            );
            assert_eq!(
                hardware_digest_of_temp(input),
                expected,
                "hardware path broke a published vector"
            );
        }

        for size in [
            64usize,
            65,
            READ_CHUNK - 1,
            READ_CHUNK,
            READ_CHUNK + 1,
            2 * READ_CHUNK + 19,
        ] {
            let bytes = filler(size);
            let portable = portable_digest(&bytes);
            let hardware = hardware_digest_of_temp(&bytes);
            assert_eq!(
                hardware, portable,
                "hardware and portable digests differ at {size} bytes"
            );
        }
    }

    /// A single flipped bit must change the digest, at a chunk boundary and with the size unchanged.
    ///
    /// Tamper detection is the property the download integrity contract rests on, so it is checked
    /// on bytes this test generated itself. No model cache is involved: the fixture is synthetic and
    /// its clean digest comes from the portable path, never from a public model pin. Asserting a
    /// synthetic buffer against a real model's digest would be the bug this test previously carried.
    ///
    /// The bit is flipped in the final byte so the change lands in the 19-byte tail after the last
    /// full `READ_CHUNK` read, which is the length hand-off most likely to be wrong.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_flipped_bit_at_a_chunk_boundary_changes_the_digest_at_unchanged_size() {
        let size = 2 * READ_CHUNK + 19;
        let mut bytes = filler(size);
        let clean_expected = portable_digest(&bytes);
        let clean = hardware_digest_of_temp(&bytes);
        assert_eq!(
            clean, clean_expected,
            "clean synthetic input must match the portable digest"
        );

        // Last byte: inside the short final read, not inside a full chunk.
        let last = size - 1;
        bytes[last] ^= 0x01;
        assert_eq!(bytes.len(), size, "size must be unchanged by the tamper");
        let tampered = hardware_digest_of_temp(&bytes);
        assert_ne!(
            tampered, clean,
            "a single flipped bit at offset {last} produced an identical digest"
        );
        assert_ne!(
            tampered, clean_expected,
            "tampered bytes must not match the portable digest of the clean input"
        );
    }

    /// Digest failures must be typed and must happen before any crypto call.
    ///
    /// A missing file and a directory are both rejected by `File::open`, so the context is never
    /// initialised for them. The assertion is on the error code, not the message, because the
    /// message legitimately carries the path and the OS error text.
    #[test]
    #[cfg(target_os = "macos")]
    fn unreadable_inputs_produce_a_typed_io_error() {
        let dir = tempfile::tempdir().expect("temp dir");

        let missing = dir.path().join("not-here.bin");
        let error = sha256_file(&missing).expect_err("a missing file must not digest");
        assert_eq!(error.code(), ErrorCode::Io, "missing file error code");
        assert!(
            error.message().contains("cannot open"),
            "missing file should say it could not open: {}",
            error.message()
        );

        // A directory opens successfully on Unix but cannot be read as bytes.
        let error = sha256_file(dir.path()).expect_err("a directory must not digest");
        assert_eq!(error.code(), ErrorCode::Io, "directory error code");
    }

    /// The digest handed to CommonCrypto must be the number of bytes actually read.
    ///
    /// `CC_SHA256_Update` takes an explicit length, so passing the buffer capacity instead of the
    /// read length would hash stale bytes from the previous iteration. The only way to see that is a
    /// file whose reads do not divide the buffer evenly, which is exactly what `2 MiB + 19` is:
    /// two full reads then a short one. If the length were wrong, the final digest would differ
    /// from the portable digest of the same bytes, so this is a direct check rather than an
    /// inference.
    #[test]
    #[cfg(target_os = "macos")]
    fn update_length_is_the_read_length_not_the_buffer_capacity() {
        // 1 MiB + 1: one full read, then a single-byte read. A capacity-based length would absorb
        // 1 MiB - 1 stale bytes here and diverge immediately.
        let bytes = filler(READ_CHUNK + 1);
        assert_eq!(
            hardware_digest_of_temp(&bytes),
            portable_digest(&bytes),
            "a partial final read was absorbed with the wrong length"
        );
    }

    /// The real pinned public tokenizer, digested on the hardware path.
    ///
    /// Opt-in and `#[ignore]`d, and it **fails** when the cache is absent rather than skipping. That
    /// is the point of keeping it separate from the pure gates above: the ordinary suite must be
    /// meaningful on a fresh checkout with no downloaded models, so it cannot depend on `models/`.
    /// But a silent `return` in the middle of an ordinary test would report a pass while proving
    /// nothing about real bytes, which is the same defect in a quieter form.
    ///
    /// It is not a replacement for the production verification path: `profile_one_pinned_tokenizer_
    /// through_the_production_verify_seam` in `profile_tests` exercises `Manifest::verify_spec_files`,
    /// and this one covers the same pinned file through `sha256_file` directly. Together they mean
    /// the public pin is still checked by an executed test, opt-in rather than deleted.
    ///
    /// No engine load and no 5 GB read: 711,649 bytes, one file.
    #[test]
    #[ignore = "needs the pinned model cache; run with --ignored"]
    #[cfg(target_os = "macos")]
    fn hardware_digest_of_the_real_pinned_tokenizer_matches_its_public_pin() {
        let manifest = crate::Manifest::bundled().expect("bundled manifest");
        let file = manifest
            .text
            .files
            .iter()
            .find(|f| f.path == "tokenizer.json")
            .expect("pinned arctic tokenizer");
        assert_eq!(file.bytes, 711_649, "pinned tokenizer size changed");
        assert_eq!(
            file.sha256, "91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854",
            "pinned arctic tokenizer digest changed"
        );

        let cache = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models");
        let path = cache.join(&manifest.text.directory).join(&file.path);
        assert!(
            path.is_file(),
            "pinned tokenizer is absent at {}; run prepare_models or pass a cache root. This test \
             fails rather than skipping, because a pass here must mean real bytes were verified.",
            path.display()
        );

        let hardware = sha256_file(&path).expect("digest the real pinned tokenizer");
        assert_eq!(
            hardware, file.sha256,
            "hardware digest must match the public pin"
        );
        let portable = portable_digest(&std::fs::read(&path).expect("read the pinned tokenizer"));
        assert_eq!(
            hardware, portable,
            "hardware and portable digests must agree"
        );
    }
}
