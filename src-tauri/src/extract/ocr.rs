//! OCR boundary.
//!
//! macOS: a Swift helper binary built by `build.rs` calls Vision. The path is
//! passed as a single argv entry and the helper is run without a shell, so no
//! filename can inject a command. Output is bounded by the helper.
//!
//! Windows: an adapter boundary that returns an explicit `Unsupported` error.
//! No stub OCR, no fabricated text.
//!
//! PDFs without a text layer route here through the indexer.

use super::Extracted;
use crate::error::{ErrorKind, ErrorKindMessage, HeftyError, Result};
use std::path::Path;
use std::process::Command;

/// Set when `build.rs` produced the helper.
pub const HELPER_ENV: &str = "HEFTY_HELPER_PATH";

#[derive(Debug, serde::Deserialize)]
struct HelperOutput {
    #[serde(default)]
    text: String,
    width: Option<u32>,
    height: Option<u32>,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    error: Option<String>,
}

/// Absolute path of the compiled helper, if this build has one.
pub fn helper_path() -> Option<std::path::PathBuf> {
    std::env::var_os(HELPER_ENV).map(std::path::PathBuf::from)
}

/// Whether native OCR can run here at all.
pub fn is_available() -> bool {
    helper_path().map(|p| p.exists()).unwrap_or(false)
}

/// Run OCR over an image.
pub fn recognize(path: &Path) -> Result<Extracted> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err(HeftyError::new(
            ErrorKind::Unsupported,
            "OCR is not available on this platform yet",
            "Windows OCR support is planned; until then only text-layer PDFs are searchable by content.",
        ))
    }
    #[cfg(target_os = "macos")]
    {
        let helper = helper_path().ok_or_else(|| {
            HeftyError::new(
                ErrorKind::Unavailable,
                "The macOS Vision helper was not built",
                "Reinstall the app so its native helper is rebuilt, then rescan this folder.",
            )
            .with_path(path)
        })?;
        run_helper(&helper, path, "ocr")
    }
}

/// Read HEIC/HEIF dimensions through ImageIO.
pub fn heif_dimensions(path: &Path) -> Result<Extracted> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err(HeftyError::new(
            ErrorKind::Unsupported,
            "HEIC images can only be read on macOS",
            "Convert the image to PNG or JPEG on a Mac, then rescan this folder.",
        )
        .with_path(path))
    }
    #[cfg(target_os = "macos")]
    {
        let helper = helper_path().ok_or_else(|| {
            HeftyError::new(
                ErrorKind::Unavailable,
                "The macOS ImageIO helper was not built",
                "Reinstall the app so its native helper is rebuilt, then rescan this folder.",
            )
            .with_path(path)
        })?;
        run_helper(&helper, path, "heif")
    }
}

#[cfg(target_os = "macos")]
fn run_helper(helper: &Path, path: &Path, mode: &str) -> Result<Extracted> {
    // No shell, so a filename cannot become a command.
    let output = Command::new(helper)
        .arg(path)
        .arg(mode)
        .output()
        .map_err(|e| {
            HeftyError::new(
                ErrorKind::Unavailable,
                format!(
                    "Could not run the native image helper: {}",
                    e.kind_message()
                ),
                "Reinstall the app, then rescan this folder.",
            )
            .with_path(path)
            .with_detail(e.to_string())
        })?;

    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let parsed: Option<HelperOutput> = serde_json::from_str(&detail).ok();
        let msg = parsed
            .and_then(|p| p.error)
            .unwrap_or_else(|| detail.trim().chars().take(160).collect());
        return Err(HeftyError::new(
            ErrorKind::Extraction,
            format!("The native image helper could not read this file: {msg}"),
            "The file may be corrupt or an unsupported format. Re-save it, then rescan.",
        )
        .with_path(path));
    }

    let parsed: HelperOutput = serde_json::from_slice(&output.stdout).map_err(|e| {
        HeftyError::new(
            ErrorKind::Extraction,
            "The native image helper returned an unreadable response",
            "Rescan this folder. If it repeats, report the file as a bug.",
        )
        .with_path(path)
        .with_detail(e.to_string())
    })?;

    let warning = parsed
        .truncated
        .then(|| "Only the first part of this image's text was indexed.".to_string());
    Ok(Extracted {
        text: super::text::normalize_ws(&parsed.text),
        width: parsed.width,
        height: parsed.height,
        ocr: !parsed.text.trim().is_empty(),
        warning,
        needs_scan_fallback: false,
    })
}

/// Decide whether a photo warrants OCR.
///
/// Screenshots and scans are the intent; ordinary photographs are skipped so
/// indexing time is not spent on images with no text.
pub fn should_ocr(name: &str, extension: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let scanned = [
        "screenshot",
        "scan",
        "receipt",
        "invoice",
        "statement",
        "passport",
        "license",
    ]
    .iter()
    .any(|k| lower.contains(k));
    scanned || matches!(extension, "tif" | "tiff")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_targets_screenshots_and_scans_by_name() {
        assert!(should_ocr("Screenshot 2026-10-04 at 10.00.00.png", "png"));
        assert!(should_ocr("invoice-october.pdf", "pdf"));
        assert!(should_ocr("Scan 0001.tiff", "tiff"));
        assert!(!should_ocr("IMG_0042.jpg", "jpg"));
    }

    #[test]
    fn non_macos_reports_unsupported_rather_than_fake_text() {
        #[cfg(not(target_os = "macos"))]
        {
            let err = recognize(Path::new("/x/a.png")).unwrap_err();
            assert_eq!(err.kind, ErrorKind::Unsupported);
            assert!(err.action.contains("planned"));
        }
    }

    #[test]
    fn helper_output_tolerates_missing_fields() {
        let o: HelperOutput = serde_json::from_str(r#"{"text":"hi"}"#).unwrap();
        assert_eq!(o.text, "hi");
        assert!(o.width.is_none());
        assert!(!o.truncated);
    }
}
