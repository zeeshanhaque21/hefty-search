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
mod manifest;
mod preprocess;
mod session;
mod status;
mod types;

pub use error::{ErrorCode, InferenceError};
pub use manifest::{ImagePreprocess, Manifest, ManifestFile, ModelSpec};
pub use status::ModelProgress;
pub use types::ModelStatus;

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
    pub fn load(&mut self) -> Result<(), InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.load(&self.root, &manifest)
    }

    /// Embeds a natural-language description into the visual space (SigLIP 2 text tower).
    ///
    /// Returns a 1152-dim L2-normalised vector comparable by cosine similarity with [`InferenceEngine::embed_image`].
    pub fn embed_visual_query(&mut self, text: &str) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_visual_query(&self.root, &manifest, text)
    }

    /// Embeds an image file into the visual space.
    ///
    /// Decoding is bounded by the manifest's `max_input_pixels` budget.
    /// Returns a 1152-dim L2-normalised vector comparable by cosine similarity with [`InferenceEngine::embed_visual_query`].
    pub fn embed_image(&mut self, path: &Path) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_image(&self.root, &manifest, path)
    }

    /// Embeds a search query into the document-text space, applying the model's trained query prefix.
    ///
    /// Returns a 768-dim L2-normalised vector comparable with [`InferenceEngine::embed_document`].
    pub fn embed_text_query(&mut self, text: &str) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_text_query(&self.root, &manifest, text)
    }

    /// Embeds document text into the document-text space, with no query prefix.
    ///
    /// Returns a 768-dim L2-normalised vector comparable with [`InferenceEngine::embed_text_query`].
    pub fn embed_document(&mut self, text: &str) -> Result<Vec<f32>, InferenceError> {
        let manifest = Manifest::bundled()?;
        self.inner.embed_document(&self.root, &manifest, text)
    }
}

/// Downloads every file pinned by the bundled manifest into `model_root`, verifying digests.
///
/// Downloads stream into a `.part` file and are renamed into place only after the SHA-256 passes.
/// Interrupted downloads leave a `.part` file that a later run resumes with a `Range` request.
/// Nothing outside `model_root` is written and no query text or local path is uploaded.
pub fn prepare_models(
    model_root: &Path,
    progress: impl FnMut(ModelProgress),
) -> Result<(), InferenceError> {
    let manifest = Manifest::bundled()?;
    download::prepare_models(model_root, &manifest, progress)
}

/// L2-normalises `vector` in place-safe fashion and returns it.
///
/// A zero or non-finite vector is rejected by the caller; this helper only scales.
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
pub(crate) fn l2_norm(vector: &[f32]) -> f32 {
    let mut sum = 0f64;
    for &v in vector {
        sum += f64::from(v) * f64::from(v);
    }
    sum.sqrt() as f32
}

/// Dot product, which equals cosine similarity for L2-normalised inputs.
#[must_use]
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len(), "cosine_similarity requires equal dimensions");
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
