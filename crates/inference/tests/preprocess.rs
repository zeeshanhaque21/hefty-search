//! Preprocessing tests: real decodes of generated images, no model needed.

use std::path::{Path, PathBuf};

use hefty_inference::manifest::ImagePreprocess;
use hefty_inference::preprocess::{load_image_tensor, tensor_shape};

fn spec() -> ImagePreprocess {
    ImagePreprocess {
        width: 256,
        height: 256,
        resample: "bicubic".to_string(),
        rescale_factor: 1.0 / 255.0,
        mean: [0.5, 0.5, 0.5],
        std: [0.5, 0.5, 0.5],
        max_input_pixels: 50_000_000,
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hefty-preprocess-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_pattern(dir: &Path, name: &str, size: u32) -> PathBuf {
    let path = dir.join(name);
    let mut image = image::RgbImage::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let pixel = if (x / 16 + y / 16) % 2 == 0 {
                image::Rgb([220, 40, 40])
            } else {
                image::Rgb([40, 90, 220])
            };
            image.put_pixel(x, y, pixel);
        }
    }
    image.save(&path).expect("write pattern");
    path
}

#[test]
fn tensor_has_the_pinned_nchw_shape_and_length() {
    let dir = temp_dir("shape");
    let path = write_pattern(&dir, "pattern.png", 320);
    let spec = spec();
    let tensor = load_image_tensor(&path, &spec).expect("load tensor");
    assert_eq!(tensor.len(), 3 * 256 * 256);
    assert_eq!(tensor_shape(&spec), vec![1, 3, 256, 256]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn normalised_values_land_in_the_expected_minus_one_to_one_range() {
    let dir = temp_dir("range");
    let path = write_pattern(&dir, "pattern.png", 64);
    let tensor = load_image_tensor(&path, &spec()).expect("load tensor");
    let min = tensor.iter().cloned().fold(f32::INFINITY, f32::min);
    let max = tensor.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    // mean 0.5 / std 0.5 over a [0,1] rescale maps 0 -> -1 and 1 -> 1.
    assert!((-1.001..=-0.5).contains(&min), "unexpected min {min}");
    assert!((0.5..=1.001).contains(&max), "unexpected max {max}");
    assert!(tensor.iter().all(|v| v.is_finite()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mid_gray_image_maps_to_near_zero() {
    let dir = temp_dir("gray");
    let path = dir.join("gray.png");
    image::RgbImage::from_pixel(40, 40, image::Rgb([128, 128, 128]))
        .save(&path)
        .expect("write gray");
    let tensor = load_image_tensor(&path, &spec()).expect("load tensor");
    let max_abs = tensor.iter().fold(0f32, |acc, v| acc.max(v.abs()));
    // 128/255 rescaled is 0.502, which normalises to about 0.004.
    assert!(
        max_abs < 0.02,
        "mid gray should normalise near zero, got {max_abs}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn non_square_images_are_resized_to_the_pinned_square() {
    let dir = temp_dir("nonsquare");
    let path = dir.join("wide.png");
    image::RgbImage::from_pixel(400, 120, image::Rgb([10, 200, 90]))
        .save(&path)
        .expect("write wide");
    let tensor = load_image_tensor(&path, &spec()).expect("load tensor");
    assert_eq!(tensor.len(), 3 * 256 * 256);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn oversized_images_are_rejected_rather_than_silently_downscaled() {
    let dir = temp_dir("too-large");
    let path = write_pattern(&dir, "big.png", 512);
    let mut small_budget = spec();
    small_budget.max_input_pixels = 1024;
    let error = load_image_tensor(&path, &small_budget).expect_err("budget must be enforced");
    assert_eq!(error.code(), hefty_inference::ErrorCode::ImageTooLarge);
    assert!(error.message().contains("budget"), "{}", error.message());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_non_image_file_is_a_decode_error() {
    let dir = temp_dir("not-an-image");
    let path = dir.join("notes.png");
    std::fs::write(&path, b"this is plain text, not a png").expect("write junk");
    let error = load_image_tensor(&path, &spec()).expect_err("junk must not decode");
    assert_eq!(error.code(), hefty_inference::ErrorCode::ImageDecodeFailed);
    // The message must name the offending file and what went wrong, in plain words.
    assert!(
        error.message().contains("notes.png"),
        "message does not name the file: {}",
        error.message()
    );
    assert!(
        error.message().to_lowercase().contains("signature")
            || error.message().to_lowercase().contains("decode")
            || error.message().to_lowercase().contains("image"),
        "message is not actionable: {}",
        error.message()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_image_is_a_decode_error_with_the_path() {
    let error = load_image_tensor(Path::new("/nope/missing.png"), &spec())
        .expect_err("missing file must fail");
    assert_eq!(error.code(), hefty_inference::ErrorCode::ImageDecodeFailed);
    assert!(
        error.message().contains("missing.png"),
        "{}",
        error.message()
    );
}

#[test]
fn a_directory_is_not_accepted_as_an_image() {
    let dir = temp_dir("directory");
    let error = load_image_tensor(&dir, &spec()).expect_err("directory must fail");
    assert_eq!(error.code(), hefty_inference::ErrorCode::ImageDecodeFailed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn jpeg_input_is_decoded() {
    let dir = temp_dir("jpeg");
    let path = dir.join("photo.jpg");
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        90,
        70,
        image::Rgb([200, 30, 30]),
    ))
    .save(&path)
    .expect("write jpeg");
    let tensor = load_image_tensor(&path, &spec()).expect("load jpeg tensor");
    assert_eq!(tensor.len(), 3 * 256 * 256);
    let _ = std::fs::remove_dir_all(&dir);
}
