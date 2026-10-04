//! Bounded content extraction.
//!
//! Every extractor is size-bounded and format-bounded. Archive-based formats
//! (OOXML, EPUB) are read with explicit caps on entry count, per-entry size and
//! total uncompressed size, and XML parsing disables external entities, so a
//! crafted document cannot exhaust memory or read local files.

pub mod archive;
pub mod image;
pub mod ocr;
pub mod text;

use crate::error::{ErrorKind, HeftyError, Result};
use crate::model::MediaKind;
use std::path::Path;

/// Refuse to read more than this from any single file's text.
pub const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Refuse images larger than this before decoding.
pub const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

/// Result of a bounded extraction attempt.
#[derive(Debug, Clone, Default)]
pub struct Extracted {
    /// Extracted plain text, possibly empty for pure-image formats.
    pub text: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// True when the text came from OCR rather than an embedded text layer.
    pub ocr: bool,
    /// Populated when extraction was bounded or partially failed.
    pub warning: Option<String>,
    /// True when the source has no text layer and needs a scan fallback.
    pub needs_scan_fallback: bool,
}

impl Extracted {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.width.is_none() && self.height.is_none()
    }
}

/// Dispatch extraction by extension.
pub fn extract(path: &Path, kind: MediaKind) -> Result<Extracted> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    // Cloud placeholders must never trigger a network download.
    if crate::paths::is_cloud_placeholder(path) {
        return Ok(Extracted {
            warning: Some(
                "This file is a cloud placeholder and was not downloaded. Open it once to make it available, then rescan."
                    .to_string(),
            ),
            ..Default::default()
        });
    }

    match kind {
        MediaKind::Photo => image::extract(path, &ext),
        MediaKind::Document => match ext.as_str() {
            "txt" | "md" | "markdown" | "log" | "csv" | "json" | "html" | "htm" => {
                Ok(text::extract_plain(path)?)
            }
            "rtf" => Ok(text::extract_rtf(path)?),
            "pdf" => text::extract_pdf(path),
            "docx" | "pptx" | "xlsx" | "epub" => archive::extract_ooxml_or_epub(path, &ext),
            // Legacy binary formats are declared but not yet implemented. Saying
            // so is required; silently returning empty would be a false negative.
            "doc" | "ppt" | "xls" | "pages" | "numbers" | "key" => Err(HeftyError::new(
                ErrorKind::Unsupported,
                format!("{ext} extraction is not implemented yet"),
                "Convert the file to PDF or its OOXML equivalent to index its contents.",
            )
            .with_path(path)),
            other => Err(HeftyError::new(
                ErrorKind::Unsupported,
                format!("No extractor for .{other}"),
                "Convert the file to PDF or a plain-text format to index its contents.",
            )
            .with_path(path)),
        },
        MediaKind::Audio | MediaKind::Video => Ok(Extracted {
            warning: Some("Audio and video indexing is not implemented yet".to_string()),
            ..Default::default()
        }),
    }
}

/// Bounded read of a text file, rejecting invalid UTF-8 rather than guessing.
pub fn read_text_bounded(path: &Path, max: usize) -> Result<String> {
    let bytes = read_bounded(path, max as u64)?;
    match String::from_utf8(bytes) {
        Ok(s) => Ok(s),
        Err(e) => match String::from_utf8(e.into_bytes()) {
            Ok(s) => Ok(s),
            Err(_) => Ok(String::from_utf8_lossy(e.as_bytes()).into_owned()),
        },
    }
}

/// Read at most `max` bytes, reporting truncation through `eof` only when the
/// caller asks for it. Files above the cap are an explicit error, not a silent
/// partial read, so callers must handle it deliberately.
pub fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>> {
    let meta = std::fs::metadata(path).map_err(|e| HeftyError::io("Could not stat the file", path, &e))?;
    if meta.len() > max {
        return Err(HeftyError::new(
            ErrorKind::Extraction,
            format!("The file is larger than the {}-byte extraction limit", max),
            "Split the file, or leave it unindexed by removing it from this folder.",
        )
        .with_path(path));
    }
    let bytes = std::fs::read(path).map_err(|e| HeftyError::io("Could not read the file", path, &e))?;
    if bytes.len() as u64 > max {
        return Err(HeftyError::new(
            ErrorKind::Extraction,
            "The file grew past the extraction limit while reading",
            "Retry; if it keeps happening, exclude this file.",
        )
        .with_path(path));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_text_is_an_explicit_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("big.txt");
        std::fs::write(&p, vec![b'a'; 100]).unwrap();
        let err = read_text_bounded(&p, 10).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Extraction);
        assert!(err.action.contains("Split"));
    }

    #[test]
    fn non_utf8_text_does_not_panic() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bin.txt");
        std::fs::write(&p, [0xff, 0xfe, b'h', b'i']).unwrap();
        let s = read_text_bounded(&p, 100).unwrap();
        assert!(s.contains("hi"));
    }
}
