//! Portable, offline, local inference for Hefty Search.
//!
//! See `README.md` in this crate for the model manifest, licences, and commands.
//!
//! Two separate embedding spaces are exposed and are never mixed:
//!
//! - visual: `embed_image` and `embed_visual_query` share the SigLIP 2 so400m space (1152 dims).
//! - text: `embed_document` and `embed_text_query` share the Snowflake arctic-embed-m-v1.5 space (768 dims).
//!
//! There is no lexical fallback. A missing, corrupt, or incompatible model is always a typed
//! [`InferenceError`].

use std::fmt;
use std::path::{Path, PathBuf};

mod download;
mod engine;
mod error;
mod hash;
#[cfg(target_os = "macos")]
mod hw_sha256;
pub mod manifest;
pub mod preprocess;
#[cfg(test)]
mod profile;
#[cfg(test)]
mod profile_tests;
mod session;
mod types;
pub mod url_policy;

pub use error::{ErrorCode, InferenceError};
pub use manifest::{ImagePreprocess, Manifest, ManifestFile, ModelSpec};
pub use types::{ModelProgress, ModelStatus};

use engine::EngineInner;

/// Constructs an unloaded engine rooted at `model_root`.
///
/// No file is read and no session is created here, so construction is cheap and cannot fail.
pub struct InferenceEngine {
    root: PathBuf,
    inner: EngineInner,
}

impl InferenceEngine {
    /// Constructs an unloaded engine. Call [`InferenceEngine::load`] before embedding.
    #[must_use]
    pub fn new(model_root: PathBuf) -> Self {
        Self {
            root: model_root,
            inner: EngineInner::new(),
        }
    }

    /// The directory this engine reads models from.
    #[must_use]
    pub fn model_root(&self) -> &Path {
        &self.root
    }

    /// Current readiness, download state, progress fraction in `0.0..=1.0`, and an actionable message.
    #[must_use]
    pub fn status(&self) -> ModelStatus {
        self.inner.status(&self.root)
    }

    /// Verifies every pinned model file by SHA-256, then loads the ONNX sessions and tokenizers.
    ///
    /// Digest verification runs on every call, including for already cached files, so a corrupted or
    /// tampered cache is reported rather than silently used.
    ///
    /// # Errors
    /// Returns a typed [`InferenceError`] when a file is missing, fails its digest, or cannot be loaded.
    pub fn load(&mut self) -> Result<(), InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.load(&self.root, &manifest)
    }

    /// Embeds a natural-language description into the visual space (SigLIP 2 text tower).
    ///
    /// Returns a 1152-dim L2-normalised vector comparable by cosine similarity with
    /// [`InferenceEngine::embed_image`].
    ///
    /// # Errors
    /// Returns a typed [`InferenceError`] when models are unloaded, the input is empty, or inference fails.
    pub fn embed_visual_query(&mut self, text: &str) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_visual_query(&self.root, &manifest, text)
    }

    /// Embeds an image file into the visual space.
    ///
    /// Decoding is bounded by the manifest's `max_input_pixels` budget.
    /// Returns a 1152-dim L2-normalised vector comparable by cosine similarity with
    /// [`InferenceEngine::embed_visual_query`].
    ///
    /// # Errors
    /// Returns a typed [`InferenceError`] when models are unloaded, the image cannot be decoded,
    /// the image exceeds the decode budget, or inference fails.
    pub fn embed_image(&mut self, path: &Path) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_image(&manifest, path)
    }

    /// Embeds a search query into the document-text space, applying the model's trained query prefix.
    ///
    /// Returns a 768-dim L2-normalised vector comparable with [`InferenceEngine::embed_document`].
    ///
    /// # Errors
    /// Returns a typed [`InferenceError`] when models are unloaded, the input is empty, or inference fails.
    pub fn embed_text_query(&mut self, text: &str) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_text_query(&self.root, &manifest, text)
    }

    /// Embeds document text into the document-text space, with no query prefix.
    ///
    /// Returns a 768-dim L2-normalised vector comparable with [`InferenceEngine::embed_text_query`].
    ///
    /// # Errors
    /// Returns a typed [`InferenceError`] when models are unloaded, the input is empty, or inference fails.
    pub fn embed_document(&mut self, text: &str) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_document(&self.root, &manifest, text)
    }
}

/// Downloads every file pinned by the bundled manifest into `model_root`, verifying digests.
///
/// Downloads stream into a `.part` file and are renamed into place only after the SHA-256 passes.
/// Interrupted downloads leave a `.part` file that a later run resumes with a `Range` request.
/// Nothing outside `model_root` is written, and no query text or local path is ever uploaded.
///
/// While this runs, any [`InferenceEngine`] over the same `model_root` reports
/// `status().downloading == true` and a live `status().progress`.
///
/// # Errors
/// Returns [`ErrorCode::DownloadFailed`], [`ErrorCode::ChecksumMismatch`], or [`ErrorCode::Io`].
pub fn prepare_models(
    model_root: &Path,
    progress: impl FnMut(ModelProgress),
) -> Result<(), InferenceError> {
    let manifest = Manifest::bundled()?;
    download::prepare_models(model_root, &manifest, progress)
}

/// L2-normalises `vector` in place and returns nothing.
///
/// Callers must reject zero or non-finite vectors; see [`download::normalize_checked`].
pub(crate) fn l2_normalize(vector: &mut [f32]) {
    let mut sum = 0f64;
    for &v in vector.iter() {
        sum += f64::from(v) * f64::from(v);
    }
    let norm = sum.sqrt();
    if norm > f64::from(f32::EPSILON) {
        let inv = (1.0 / norm) as f32;
        for v in vector.iter_mut() {
            *v *= inv;
        }
    }
}

/// Euclidean norm of `vector`.
#[must_use]
pub fn l2_norm(vector: &[f32]) -> f32 {
    let mut sum = 0f64;
    for &v in vector {
        sum += f64::from(v) * f64::from(v);
    }
    sum.sqrt() as f32
}

/// Dot product, which equals cosine similarity for L2-normalised inputs.
///
/// # Panics
/// Panics when the dimensions differ, because a mismatched comparison is a programming error.
#[must_use]
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(
        a.len(),
        b.len(),
        "cosine_similarity requires equal dimensions"
    );
    let mut acc = 0f64;
    for i in 0..a.len() {
        acc += f64::from(a[i]) * f64::from(b[i]);
    }
    acc as f32
}

/// Formats a byte count for human-readable status and error messages.
pub(crate) fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

impl fmt::Debug for InferenceEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InferenceEngine")
            .field("model_root", &self.root)
            .field("status", &self.status())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l2_norm_is_one_after_normalisation() {
        let mut vector = vec![3.0f32, 4.0, 0.0];
        l2_normalize(&mut vector);
        assert!(
            (l2_norm(&vector) - 1.0).abs() < 1e-6,
            "got {}",
            l2_norm(&vector)
        );
        assert!((vector[0] - 0.6).abs() < 1e-6);
        assert!((vector[1] - 0.8).abs() < 1e-6);
    }

    #[test]
    fn zero_vector_normalisation_is_a_no_op_not_a_nan() {
        let mut vector = vec![0.0f32; 4];
        l2_normalize(&mut vector);
        assert_eq!(vector, vec![0.0f32; 4]);
    }

    #[test]
    fn cosine_similarity_is_dot_product_and_tracks_angle_for_unit_vectors() {
        let a = vec![1.0f32, 0.0];
        let b = vec![0.0f32, 1.0];
        // Same direction, larger magnitude: the dot product scales, the angle does not.
        let scaled = vec![2.0f32, 0.0];
        assert!((cosine_similarity(&a, &a) - 1.0).abs() < 1e-6);
        assert!(cosine_similarity(&a, &b).abs() < 1e-6);
        assert!((cosine_similarity(&a, &scaled) - 2.0).abs() < 1e-6);

        let mut unit_scaled = scaled.clone();
        l2_normalize(&mut unit_scaled);
        assert!((cosine_similarity(&a, &unit_scaled) - 1.0).abs() < 1e-6);

        // A 45-degree vector: both components 1/sqrt(2).
        let diagonal = vec![
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ];
        assert!((cosine_similarity(&a, &diagonal) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    }

    #[test]
    fn human_bytes_scales() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1024), "1.0 KiB");
        assert_eq!(human_bytes(1024 * 1024 * 3 / 2), "1.5 MiB");
    }
}
