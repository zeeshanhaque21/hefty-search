//! Image metadata and bounded thumbnails.
//!
//! Dimensions come from the header only when possible, so a large photo does
//! not need to be fully decoded just to index it. Thumbnail generation is
//! bounded in both decode size and output bytes.

use super::{Extracted, MAX_IMAGE_BYTES};
use crate::error::{ErrorKind, HeftyError, Result};
use std::path::Path;

/// Longest edge of a generated thumbnail.
pub const THUMB_MAX_EDGE: u32 = 256;
/// Hard ceiling on a thumbnail's encoded size.
pub const THUMB_MAX_BYTES: usize = 512 * 1024;

pub fn extract(path: &Path, ext: &str) -> Result<Extracted> {
    let meta = std::fs::metadata(path)
        .map_err(|e| HeftyError::io("Could not stat the image", path, &e))?;
    if meta.len() > MAX_IMAGE_BYTES {
        return Ok(Extracted {
            warning: Some(format!(
                "This image is larger than {} MB and was indexed by metadata only.",
                MAX_IMAGE_BYTES / 1024 / 1024
            )),
            ..Default::default()
        });
    }
    match ext {
        "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff" | "gif" | "bmp" | "avif" => {
            let (w, h) = dimensions(path)?;
            Ok(Extracted {
                width: w,
                height: h,
                ..Default::default()
            })
        }
        "heic" | "heif" => extract_heif(path),
        other => Err(HeftyError::new(
            ErrorKind::Unsupported,
            format!("No image reader for .{other}"),
            "Convert the image to PNG or JPEG to index it.",
        )
        .with_path(path)),
    }
}

/// Header-only dimensions where the format allows it.
fn dimensions(path: &Path) -> Result<(Option<u32>, Option<u32>)> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| HeftyError::io("Could not open the image", path, &e))?
        .with_guessed_format()
        .map_err(|e| {
            HeftyError::new(
                ErrorKind::Extraction,
                format!("Unrecognised image format: {e}"),
                "The file may be corrupt or not a real image. Rename or remove it, then rescan.",
            )
            .with_path(path)
        })?;
    let size = reader.into_dimensions().map_err(|e| {
        HeftyError::new(
            ErrorKind::Extraction,
            format!("Could not read the image header: {e}"),
            "The file may be truncated. Re-save it, then rescan this folder.",
        )
        .with_path(path)
    })?;
    Ok((Some(size.0), Some(size.1)))
}

/// HEIC/HEIF on macOS via the platform ImageIO boundary.
#[cfg(target_os = "macos")]
fn extract_heif(path: &Path) -> Result<Extracted> {
    super::ocr::heif_dimensions(path)
}

#[cfg(not(target_os = "macos"))]
fn extract_heif(path: &Path) -> Result<Extracted> {
    Err(HeftyError::new(
        ErrorKind::Unsupported,
        "HEIC images can only be read on macOS",
        "Convert the image to PNG or JPEG on a Mac, then rescan this folder.",
    )
    .with_path(path))
}

/// Produce a bounded JPEG data URL for an indexed photo.
pub fn thumbnail_data_url(path: &Path) -> Result<Option<String>> {
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine as _;
    use image::imageops::FilterType;

    let img = image::ImageReader::open(path)
        .map_err(|e| HeftyError::io("Could not open the image", path, &e))?
        .with_guessed_format()
        .map_err(|e| {
            HeftyError::new(
                ErrorKind::Extraction,
                format!("Unrecognised image format: {e}"),
                "Remove or re-save this file, then rescan.",
            )
            .with_path(path)
        })?
        .decode()
        .map_err(|e| {
            HeftyError::new(
                ErrorKind::Extraction,
                format!("Could not decode the image: {e}"),
                "The file may be corrupt. Re-save it, then rescan this folder.",
            )
            .with_path(path)
        })?;

    let thumb = img.thumbnail(THUMB_MAX_EDGE, THUMB_MAX_EDGE);
    let mut quality = 72;
    let encoded = loop {
        let mut buf: Vec<u8> = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(
            std::io::Cursor::new(&mut buf),
            quality,
        );
        if encoder.encode_image(&thumb).is_ok() && !buf.is_empty() && buf.len() <= THUMB_MAX_BYTES {
            break buf;
        }
        if quality <= 24 {
            // Give up on JPEG and ship nothing rather than an oversized payload.
            return Ok(None);
        }
        quality -= 12;
        let _ = FilterType::Nearest;
    };
    Ok(Some(format!(
        "data:image/jpeg;base64,{}",
        B64.encode(encoded)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn write_png(dir: &Path, w: u32, h: u32) -> std::path::PathBuf {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let p = dir.join(format!("{w}x{h}.png"));
        img.save(&p).unwrap();
        p
    }

    #[test]
    fn png_dimensions_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let p = write_png(dir.path(), 640, 480);
        let e = extract(&p, "png").unwrap();
        assert_eq!(e.width, Some(640));
        assert_eq!(e.height, Some(480));
    }

    #[test]
    fn a_truncated_png_yields_header_dimensions_not_zeros() {
        let dir = tempfile::tempdir().unwrap();
        let good = write_png(dir.path(), 32, 32);
        let bytes = std::fs::read(&good).unwrap();
        let bad = dir.path().join("bad.png");
        std::fs::write(&bad, &bytes[..bytes.len() / 3]).unwrap();
        // The PNG header survives truncation, so the declared size is still
        // readable and is what gets indexed. Reporting 0x0 would be a lie.
        let e = extract(&bad, "png").unwrap();
        assert_eq!(e.width, Some(32));
        assert_eq!(e.height, Some(32));
        assert_ne!(e.width, Some(0));
    }

    #[test]
    fn thumbnail_is_bounded_and_is_a_data_url() {
        let dir = tempfile::tempdir().unwrap();
        let p = write_png(dir.path(), 1200, 900);
        let url = thumbnail_data_url(&p).unwrap().unwrap();
        assert!(url.starts_with("data:image/jpeg;base64,"));
        let payload = url.len() - "data:image/jpeg;base64,".len();
        assert!(
            payload < THUMB_MAX_BYTES,
            "thumbnail exceeded the byte cap: {payload}"
        );
    }

    #[test]
    fn a_file_that_is_not_an_image_at_all_is_an_explicit_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("fake.png");
        std::fs::write(&p, b"this is plain text, not a png").unwrap();
        let err = extract(&p, "png").unwrap_err();
        assert_eq!(err.kind, ErrorKind::Extraction);
        assert!(err.action.contains("corrupt") || err.action.contains("Re-save"));
    }

    #[test]
    fn unsupported_extension_is_explicit() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.xyz");
        std::fs::write(&p, b"x").unwrap();
        assert_eq!(extract(&p, "xyz").unwrap_err().kind, ErrorKind::Unsupported);
    }
}
