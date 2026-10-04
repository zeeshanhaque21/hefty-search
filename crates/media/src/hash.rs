//! Streaming SHA-256 over a file.
//!
//! Inputs can be gigabytes, so the file is digested in fixed-size chunks rather
//! than read into memory. This is how the engine proves a source was not mutated
//! by the run and which model bytes produced a transcript.

use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::MediaError;

/// Read size for the digest loop. 64 KiB keeps memory flat on large inputs.
const CHUNK: usize = 64 * 1024;

/// Hex-encoded SHA-256 of the file at `path`.
pub(crate) fn sha256_file(path: &Path) -> Result<String, MediaError> {
    let file = std::fs::File::open(path).map_err(|e| MediaError::io("open", path, e))?;
    let mut reader = std::io::BufReader::with_capacity(CHUNK, file);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; CHUNK];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| MediaError::io("read", path, e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Hex encoding without pulling in a formatting dependency.
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_of_a_known_input_matches_the_published_value() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("payload.bin");
        // "abc" is the canonical SHA-256 test vector.
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(
            sha256_file(&file).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn digest_of_an_empty_file_matches_the_published_value() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("empty.bin");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(
            sha256_file(&file).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn digest_spans_more_than_one_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("big.bin");
        let payload = vec![0x5a_u8; CHUNK * 2 + 17];
        std::fs::write(&file, &payload).unwrap();
        assert_eq!(sha256_file(&file).unwrap().len(), 64);
    }

    #[test]
    fn missing_file_is_an_io_error_naming_only_the_file() {
        let err = sha256_file(Path::new("/nowhere/secret-name.bin")).unwrap_err();
        assert_eq!(err.code(), "media/io");
        assert!(format!("{err}").contains("secret-name.bin"));
        assert!(!format!("{err}").contains("/nowhere"));
    }

    #[test]
    fn hex_is_lowercase_and_fixed_width() {
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
        assert_eq!(hex(&[0xab]), "ab");
    }
}
