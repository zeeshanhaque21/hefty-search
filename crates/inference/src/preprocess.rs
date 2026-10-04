use std::path::Path;

use image::imageops::FilterType;
use image::{ImageReader, Limits};

use crate::error::{ErrorCode, InferenceError};
use crate::manifest::ImagePreprocess;

/// Decodes `path` and returns an NCHW `f32` tensor buffer matching the pinned preprocessing.
///
/// Values are scaled by `rescale_factor`, normalised per channel, and laid out as
/// `[1, 3, height, width]`.
///
/// # Errors
/// Returns [`ErrorCode::ImageTooLarge`] when the file exceeds the bounded pixel budget and
/// [`ErrorCode::ImageDecodeFailed`] when the bytes are not a decodable image.
pub fn load_image_tensor(path: &Path, spec: &ImagePreprocess) -> Result<Vec<f32>, InferenceError> {
    let metadata = std::fs::metadata(path).map_err(|e| {
        InferenceError::new(
            ErrorCode::ImageDecodeFailed,
            format!("cannot read image {}: {e}", path.display()),
        )
    })?;
    if !metadata.is_file() {
        return Err(InferenceError::new(
            ErrorCode::ImageDecodeFailed,
            format!("{} is not a regular file", path.display()),
        ));
    }

    let mut reader = ImageReader::open(path).map_err(|e| {
        InferenceError::new(
            ErrorCode::ImageDecodeFailed,
            format!("cannot open image {}: {e}", path.display()),
        )
    })?;
    reader = reader.with_guessed_format().map_err(|e| {
        InferenceError::new(
            ErrorCode::ImageDecodeFailed,
            format!("cannot inspect image {}: {e}", path.display()),
        )
    })?;
    // Check the declared dimensions before allocating anything, so an oversized image is a typed
    // ImageTooLarge rather than a generic decode failure from the decoder's own limits.
    let (declared_width, declared_height) = reader.into_dimensions().map_err(|e| {
        InferenceError::new(
            ErrorCode::ImageDecodeFailed,
            format!("cannot read the dimensions of {}: {e}", path.display()),
        )
    })?;
    let declared_pixels = u64::from(declared_width).saturating_mul(u64::from(declared_height));
    if declared_pixels > spec.max_input_pixels {
        return Err(too_large(
            path,
            declared_width,
            declared_height,
            declared_pixels,
            spec,
        ));
    }

    let reader = ImageReader::open(path)
        .map_err(|e| {
            InferenceError::new(
                ErrorCode::ImageDecodeFailed,
                format!("cannot reopen image {}: {e}", path.display()),
            )
        })?
        .with_guessed_format()
        .map_err(|e| {
            InferenceError::new(
                ErrorCode::ImageDecodeFailed,
                format!("cannot inspect image {}: {e}", path.display()),
            )
        })?;
    // Bound the decode so a decompression bomb cannot exhaust memory.
    let mut limits = Limits::no_limits();
    limits.max_alloc = Some(spec.max_input_pixels.saturating_mul(4));
    let mut reader = reader;
    reader.limits(limits);
    let decoded = reader.decode().map_err(|e| {
        InferenceError::new(
            ErrorCode::ImageDecodeFailed,
            format!(
                "cannot decode image {}: {e}. Only PNG, JPEG, WebP, BMP, GIF, and TIFF are supported.",
                path.display()
            ),
        )
    })?;

    // Re-check after decode: a container can under-report its dimensions.
    let width = u64::from(decoded.width());
    let height = u64::from(decoded.height());
    let pixels = width.saturating_mul(height);
    if pixels > spec.max_input_pixels {
        return Err(too_large(
            path,
            u32::try_from(width).unwrap_or(u32::MAX),
            u32::try_from(height).unwrap_or(u32::MAX),
            pixels,
            spec,
        ));
    }

    to_tensor(&decoded, spec)
}

fn too_large(
    path: &Path,
    width: u32,
    height: u32,
    pixels: u64,
    spec: &ImagePreprocess,
) -> InferenceError {
    InferenceError::new(
        ErrorCode::ImageTooLarge,
        format!(
            "image {} is {width}x{height} ({pixels} pixels), above the {} pixel decode budget",
            path.display(),
            spec.max_input_pixels
        ),
    )
}

/// Resizes, rescales, normalises, and packs an image into NCHW `f32`.
///
/// # Errors
/// Returns [`ErrorCode::ManifestInvalid`] when the manifest pins an unsupported resample filter.
pub fn to_tensor(
    image: &image::DynamicImage,
    spec: &ImagePreprocess,
) -> Result<Vec<f32>, InferenceError> {
    let resized = image.resize_exact(spec.width, spec.height, filter_for(spec)?);
    let rgb = resized.to_rgb8();
    let mut tensor = vec![0f32; 3 * spec.height as usize * spec.width as usize];
    let plane = spec.height as usize * spec.width as usize;
    for (i, pixel) in rgb.pixels().enumerate() {
        for channel in 0..3usize {
            let raw = pixel[channel];
            let value = f32::from(raw) * spec.rescale_factor;
            let normalized = (value - spec.mean[channel]) / spec.std[channel];
            tensor[channel * plane + i] = normalized;
        }
    }
    Ok(tensor)
}

/// Shape of the tensor produced by [`to_tensor`] for this spec.
#[must_use]
pub fn tensor_shape(spec: &ImagePreprocess) -> Vec<i64> {
    vec![1, 3, i64::from(spec.height), i64::from(spec.width)]
}

/// Maps the manifest's resample name to an image-crate filter.
///
/// The upstream `preprocessor_config.json` pins `"resample": 2`, which is Pillow's `BILINEAR`, so
/// bilinear is what the pinned weights were converted and evaluated with. Guessing a fancier filter
/// would silently degrade retrieval quality, so an unknown name is rejected rather than defaulted.
///
/// # Errors
/// Returns [`ErrorCode::ManifestInvalid`] when the manifest pins an unsupported filter.
pub fn filter_for(spec: &ImagePreprocess) -> Result<FilterType, InferenceError> {
    match spec.resample.as_str() {
        "bilinear" => Ok(FilterType::Triangle),
        "nearest" => Ok(FilterType::Nearest),
        "bicubic" => Ok(FilterType::CatmullRom),
        other => Err(InferenceError::new(
            ErrorCode::ManifestInvalid,
            format!(
                "unsupported image resample filter {other:?}; the pinned model config uses bilinear"
            ),
        )),
    }
}
