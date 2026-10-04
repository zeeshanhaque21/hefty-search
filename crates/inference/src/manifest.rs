use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, InferenceError};

/// The pinned manifest, checked into the crate at `models/manifest.json`.
///
/// Digests are the real published Hugging Face LFS object ids for the pinned revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Manifest format version.
    pub schema_version: u32,
    /// Where the pinned metadata came from.
    pub generated_from: String,
    /// SigLIP 2 spec: shared image and visual-query space.
    pub visual: ModelSpec,
    /// Snowflake arctic-embed spec: document-text space.
    pub text: ModelSpec,
}

/// One pinned model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSpec {
    /// Directory name under the model root.
    pub id: String,
    /// Upstream model this export was converted from.
    pub base_model: String,
    /// Hugging Face repository the files are fetched from.
    pub repository: String,
    /// Immutable pinned commit.
    pub revision: String,
    /// SPDX licence identifier declared by the upstream card.
    pub license: String,
    /// Where the licence is declared.
    pub license_url: String,
    /// Length of the L2-normalised output vectors.
    pub embedding_dim: usize,
    /// Trained context length in tokens. Longer input is truncated.
    pub max_sequence_length: usize,
    /// Prefix prepended to queries only, as required by the model's training.
    pub query_prefix: String,
    /// Directory under the model root holding the files.
    pub directory: String,
    /// Image preprocessing parameters, present only for the visual model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImagePreprocess>,
    /// Every file that must exist, with its pinned digest and size.
    pub files: Vec<ManifestFile>,
}

/// Image preprocessing parameters, taken from the model's own `preprocessor_config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePreprocess {
    /// Target width in pixels.
    pub width: u32,
    /// Target height in pixels.
    pub height: u32,
    /// Resampling filter name: `bilinear`, `nearest`, or `bicubic`.
    ///
    /// Named after Pillow's `resample` integers in the model's own `preprocessor_config.json`, so
    /// `bilinear` here means what it means upstream. The bundled manifest pins `bilinear` because
    /// that config pins `"resample": 2`, which is Pillow's `BILINEAR`, not bicubic.
    /// See [`crate::preprocess::filter_for`] for the mapping and the error on an unknown name.
    pub resample: String,
    /// Multiplier applied to 8-bit samples before normalisation.
    pub rescale_factor: f32,
    /// Per-channel mean.
    pub mean: [f32; 3],
    /// Per-channel standard deviation.
    pub std: [f32; 3],
    /// Hard decode budget in pixels. Larger images are rejected, not downscaled.
    pub max_input_pixels: u64,
}

/// One pinned file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestFile {
    /// Path relative to the model's directory under the model root.
    pub path: String,
    /// Absolute download URL at the pinned revision.
    pub url: String,
    /// Lowercase hex SHA-256. Never empty.
    pub sha256: String,
    /// Published byte length, used for progress accounting and a cheap pre-check.
    pub bytes: u64,
}

const BUNDLED_MANIFEST: &str = include_str!("../models/manifest.json");

impl Manifest {
    /// Parses the manifest checked into this crate.
    ///
    /// # Errors
    /// Returns [`ErrorCode::ManifestInvalid`] when the bundled manifest is unparsable or internally inconsistent.
    pub fn bundled() -> Result<Self, InferenceError> {
        let manifest: Self = serde_json::from_str(BUNDLED_MANIFEST).map_err(|e| {
            InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("bundled model manifest is not valid JSON: {e}"),
            )
        })?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Parses a manifest from a JSON string. Used by tests and tooling.
    ///
    /// # Errors
    /// Returns [`ErrorCode::ManifestInvalid`] when the JSON is unparsable or inconsistent.
    pub fn from_json(json: &str) -> Result<Self, InferenceError> {
        let manifest: Self = serde_json::from_str(json).map_err(|e| {
            InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("model manifest is not valid JSON: {e}"),
            )
        })?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Rejects a manifest that could not produce trustworthy embeddings.
    ///
    /// # Errors
    /// Returns [`ErrorCode::ManifestInvalid`] with the specific inconsistency.
    pub fn validate(&self) -> Result<(), InferenceError> {
        if self.schema_version != 1 {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("unsupported manifest schemaVersion {}", self.schema_version),
            ));
        }
        self.visual.validate_spec("visual")?;
        self.text.validate_spec("text")?;
        if self.visual.image.is_none() {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                "visual model spec is missing its image preprocessing block",
            ));
        }
        if self.visual.query_prefix != self.text.query_prefix && self.text.query_prefix.is_empty() {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                "text model spec must declare a query prefix or an explicitly empty one",
            ));
        }
        Ok(())
    }

    /// Verifies every pinned file of `spec` under `root` by SHA-256, without loading a session.
    ///
    /// Useful for a settings screen that must report per-model readiness.
    ///
    /// # Errors
    /// Returns [`ErrorCode::ModelsMissing`] for an absent file and [`ErrorCode::ChecksumMismatch`]
    /// for a file whose digest does not match the pin.
    pub fn verify_spec_files(root: &Path, spec: &ModelSpec) -> Result<(), InferenceError> {
        crate::download::verify_spec_files(root, spec)
    }

    /// Absolute path of `file` for `spec` under `root`.
    #[must_use]
    pub fn file_path(root: &Path, spec: &ModelSpec, file: &ManifestFile) -> PathBuf {
        root.join(&spec.directory).join(&file.path)
    }

    /// Total pinned bytes across both models.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        let sum = |spec: &ModelSpec| spec.files.iter().map(|f| f.bytes).sum::<u64>();
        sum(&self.visual) + sum(&self.text)
    }

    /// The pinned file entry for a relative path inside a model's directory, if any.
    #[must_use]
    pub fn find_file<'a>(&'a self, spec: &'a ModelSpec, path: &str) -> Option<&'a ManifestFile> {
        spec.files.iter().find(|f| f.path == path)
    }
}

impl ModelSpec {
    /// Rejects a spec that could not produce trustworthy embeddings.
    ///
    /// URL policy is checked here, before any network call, so a tampered manifest cannot send a
    /// request to a host outside the allowlist. See [`crate::url_policy`].
    ///
    /// # Errors
    /// Returns [`ErrorCode::ManifestInvalid`] with the specific inconsistency.
    pub fn validate_spec(&self, label: &str) -> Result<(), InferenceError> {
        if self.id.is_empty() || self.directory.is_empty() || self.repository.is_empty() {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("{label} model spec is missing id, directory, or repository"),
            ));
        }
        if self.license.is_empty() {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("{label} model {} declares no licence", self.id),
            ));
        }
        if self.revision.len() < 7 {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("{label} model {} is not pinned to a revision", self.id),
            ));
        }
        if self.embedding_dim == 0 {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("{label} model {} declares embeddingDim 0", self.id),
            ));
        }
        if self.max_sequence_length == 0 {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("{label} model {} declares maxSequenceLength 0", self.id),
            ));
        }
        if self.files.is_empty() {
            return Err(InferenceError::new(
                ErrorCode::ManifestInvalid,
                format!("{label} model {} pins no files", self.id),
            ));
        }
        for file in &self.files {
            let valid_digest = file.sha256.len() == 64
                && file
                    .sha256
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
            if !valid_digest {
                return Err(InferenceError::new(
                    ErrorCode::ManifestInvalid,
                    format!(
                        "{label} model {} file {} must pin a 64-character lowercase hex sha256",
                        self.id, file.path
                    ),
                ));
            }
            if file.url.is_empty() || file.bytes == 0 {
                return Err(InferenceError::new(
                    ErrorCode::ManifestInvalid,
                    format!(
                        "{label} model {} file {} must pin a url and a nonzero size",
                        self.id, file.path
                    ),
                ));
            }
            // Refuse a url the download policy would reject, before any socket is opened.
            crate::url_policy::UrlPolicy::default().check(&file.url)?;
            if file.path.contains("..") || file.path.starts_with('/') {
                return Err(InferenceError::new(
                    ErrorCode::ManifestInvalid,
                    format!(
                        "{label} model {} file path {} must be relative and must not escape the model directory",
                        self.id, file.path
                    ),
                ));
            }
            if !file.url.contains(&self.revision) {
                return Err(InferenceError::new(
                    ErrorCode::ManifestInvalid,
                    format!(
                        "{label} model {} file {} is not pinned to revision {}",
                        self.id, file.path, self.revision
                    ),
                ));
            }
        }
        Ok(())
    }
}
