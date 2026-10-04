use std::fs::File;
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::{ErrorCode, InferenceError};
use crate::manifest::ManifestFile;

/// Streams `path` and returns its lowercase hex SHA-256.
pub(crate) fn sha256_file(path: &Path) -> Result<String, InferenceError> {
    let mut file = File::open(path).map_err(|e| {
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
    Ok(hex(&hasher.finalize()))
}

/// Hashes `bytes`.
pub(crate) fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(byte & 0x0f), 16).unwrap_or('0'));
    }
    out
}

/// True when `file` exists and its size matches the pinned length.
pub(crate) fn size_matches(path: &Path, expected: u64) -> bool {
    std::fs::metadata(path).map(|m| m.len() == expected).unwrap_or(false)
}

/// Verifies a cached file against its pinned digest, re-hashing even if the size already matches.
///
/// # Errors
/// Returns [`ErrorCode::ModelsMissing`] when absent and [`ErrorCode::ChecksumMismatch`] on a digest mismatch.
pub(crate) fn verify_file(root: &Path, file: &ManifestFile) -> Result<(), InferenceError> {
    let path = root.join(&file.path);
    if !path.is_file() {
        return Err(InferenceError::new(
            ErrorCode::ModelsMissing,
            format!(
                "model file {} is missing from {}. Run prepare_models to download the pinned model set.",
                file.path,
                root.display()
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
