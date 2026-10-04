//! Adapter to the inference crate.
//!
//! The backend adapts to `hefty_inference`'s published signatures (see
//! docs/CONTRACTS.md) and never edits that crate. Every failure path here
//! fails closed: a missing or broken model set yields `semantic_ready = false`
//! plus an explicit warning, so lexical results are never presented as proof
//! that semantic retrieval works.

use crate::error::{ErrorKind, HeftyError, Result};
use crate::model::ModelStatus;
use crate::search::fusion::QueryPlan;
use hefty_inference::{InferenceEngine, InferenceError, ModelProgress};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Owns the engine. The crate's methods take `&mut self`, so the engine is
/// behind a mutex; embedding is serialised, which also keeps memory bounded.
pub struct InferenceBridge {
    engine: Mutex<InferenceEngine>,
    model_root: PathBuf,
}

/// Truncate a model message to something a status line can display.
fn shorten(msg: &str) -> String {
    const MAX: usize = 240;
    let t = msg.trim();
    if t.chars().count() <= MAX {
        return t.to_string();
    }
    t.chars().take(MAX).collect::<String>() + "…"
}

fn to_hefty_error(context: &str, e: InferenceError) -> HeftyError {
    use hefty_inference::ErrorCode as C;
    let code = e.code();
    let kind = match code {
        // The model set is absent or unusable: the user must fetch it.
        C::ModelsMissing | C::ChecksumMismatch | C::NotLoaded | C::ManifestInvalid => {
            ErrorKind::Unavailable
        }
        C::EmptyInput => ErrorKind::InvalidArgument,
        C::ImageTooLarge => ErrorKind::InvalidArgument,
        C::ImageDecodeFailed | C::UnexpectedModelOutput | C::ModelUnreadable => {
            ErrorKind::Extraction
        }
        C::DownloadFailed | C::Io => ErrorKind::Io,
        C::Runtime => ErrorKind::Internal,
    };
    let action = match kind {
        ErrorKind::Unavailable => {
            "Run Prepare models to download and verify the local model set, then retry.".to_string()
        }
        ErrorKind::InvalidArgument => {
            "Choose a different item, or exclude this file from the folder.".to_string()
        }
        ErrorKind::Extraction => {
            "Re-save the file so it is readable, then rescan this folder.".to_string()
        }
        _ => "Retry. If it persists, re-run Prepare models to repair the local model set."
            .to_string(),
    };
    HeftyError::new(
        kind,
        format!("{context}: {}", shorten(&e.to_string())),
        action,
    )
}

impl InferenceBridge {
    pub fn new(model_root: PathBuf) -> Self {
        Self {
            engine: Mutex::new(InferenceEngine::new(model_root.clone())),
            model_root,
        }
    }

    pub fn model_root(&self) -> &Path {
        &self.model_root
    }

    /// Current readiness. Never reports ready without a verified model set.
    pub fn status(&self) -> ModelStatus {
        let Ok(engine) = self.engine.lock() else {
            return ModelStatus {
                ready: false,
                downloading: false,
                progress: 0.0,
                message: "The inference engine is unavailable. Restart Hefty Search.".to_string(),
            };
        };
        let s = engine.status();
        ModelStatus {
            ready: s.ready,
            downloading: s.downloading,
            progress: s.progress,
            message: shorten(&s.message),
        }
    }

    /// Verify digests and load sessions. Errors are surfaced, never swallowed.
    pub fn load(&self) -> Result<()> {
        let mut engine = self.engine.lock().map_err(|_| {
            HeftyError::new(
                ErrorKind::Internal,
                "The inference engine is unavailable",
                "Restart Hefty Search, then retry.",
            )
        })?;
        engine
            .load()
            .map_err(|e| to_hefty_error("Could not load the local models", e))
    }

    /// Download and verify every pinned model. Progress is reported via `on_progress`.
    pub fn prepare(&self, mut on_progress: impl FnMut(f32, String)) -> Result<()> {
        hefty_inference::prepare_models(&self.model_root, |p: ModelProgress| {
            on_progress(p.fraction(), shorten(&p.message));
        })
        .map_err(|e| to_hefty_error("Could not prepare the local models", e))
    }

    /// Embed an indexed image into the visual space.
    pub fn embed_image(&self, path: &Path) -> Result<Option<Vec<f32>>> {
        self.embed(|e| e.embed_image(path), "Could not embed the image")
    }

    /// Embed document text into the text space.
    pub fn embed_document(&self, text: &str) -> Result<Option<Vec<f32>>> {
        self.embed(
            |e| e.embed_document(text),
            "Could not embed the document text",
        )
    }

    /// Embed a natural-language query into the visual space.
    pub fn embed_visual_query(&self, text: &str) -> Result<Option<Vec<f32>>> {
        self.embed(
            |e| e.embed_visual_query(text),
            "Could not embed the visual query",
        )
    }

    /// Embed a query into the document-text space.
    pub fn embed_text_query(&self, text: &str) -> Result<Option<Vec<f32>>> {
        self.embed(
            |e| e.embed_text_query(text),
            "Could not embed the text query",
        )
    }

    /// Run one embedding call, mapping "models absent" to `Ok(None)`.
    ///
    /// Returning `Ok(None)` rather than an error keeps the caller on the
    /// lexical path with an explicit warning, instead of failing the whole
    /// search when models are simply not installed yet.
    fn embed(
        &self,
        f: impl FnOnce(&mut InferenceEngine) -> std::result::Result<Vec<f32>, InferenceError>,
        context: &str,
    ) -> Result<Option<Vec<f32>>> {
        let mut engine = match self.engine.lock() {
            Ok(e) => e,
            Err(_) => {
                return Ok(None);
            }
        };
        match f(&mut engine) {
            Ok(v) if v.iter().all(|x| x.is_finite()) => Ok(Some(v)),
            Ok(_) => Ok(None),
            Err(e) if is_unavailable(&e) => Ok(None),
            Err(e) => Err(to_hefty_error(context, e)),
        }
    }

    /// Build a query plan. Never fails: a missing model set produces a plan with
    /// `semantic_ready = false` and an actionable warning.
    pub fn plan_query(&self, query: &str, can_visual: bool) -> QueryPlan {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return QueryPlan::default();
        }
        let status = self.status();
        if !status.ready {
            return QueryPlan {
                visual: None,
                text: None,
                semantic_ready: false,
                warnings: vec![
                    "Models are not ready, so these results are lexical and filename matches only."
                        .to_string(),
                ],
            };
        }

        let mut warnings = Vec::new();
        let text = match self.embed_text_query(trimmed) {
            Ok(Some(v)) => Some(v),
            Ok(None) => {
                warnings.push(
                    "The text model could not run, so semantic ranking was skipped for this query."
                        .to_string(),
                );
                None
            }
            Err(e) => {
                warnings.push(e.message);
                None
            }
        };
        // A visual query is only worth running when the library actually holds
        // visual vectors, which avoids a pointless model call.
        let visual = if can_visual {
            match self.embed_visual_query(trimmed) {
                Ok(v) => v,
                Err(e) => {
                    warnings.push(e.message);
                    None
                }
            }
        } else {
            None
        };

        let semantic_ready = text.is_some() || visual.is_some();
        QueryPlan {
            visual,
            text,
            semantic_ready,
            warnings,
        }
    }
}

/// True when the failure means "models are absent or unusable", which the
/// caller maps to the lexical path rather than to a hard error.
fn is_unavailable(e: &InferenceError) -> bool {
    use hefty_inference::ErrorCode as C;
    matches!(
        e.code(),
        C::ModelsMissing | C::ChecksumMismatch | C::NotLoaded | C::ManifestInvalid
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests use a throwaway model root and never touch a user model directory
    /// or the user keychain.
    fn bridge() -> InferenceBridge {
        let dir = tempfile::tempdir().expect("tempdir");
        // Leak the dir so the engine's root outlives the test.
        let root = dir.keep();
        InferenceBridge::new(root)
    }

    #[test]
    fn status_is_not_ready_without_models() {
        let s = bridge().status();
        assert!(!s.ready, "an empty model root must not report ready");
        assert!(!s.ready);
        assert!(
            !s.message.is_empty(),
            "an unready engine must explain itself"
        );
        assert!(!s.downloading);
    }

    #[test]
    fn load_without_models_is_an_explicit_error_not_ok() {
        let err = bridge().load().unwrap_err();
        assert_eq!(err.kind, ErrorKind::Unavailable);
        assert!(
            err.action.contains("Prepare models"),
            "action must be actionable: {}",
            err.action
        );
    }

    #[test]
    fn plan_query_fails_closed_without_models() {
        let plan = bridge().plan_query("a sandy beach", true);
        assert!(!plan.semantic_ready);
        assert!(plan.visual.is_none());
        assert!(plan.text.is_none());
        assert_eq!(plan.warnings.len(), 1);
        assert!(plan.warnings[0].contains("lexical"));
    }

    #[test]
    fn plan_for_empty_query_is_inert() {
        let plan = bridge().plan_query("   ", true);
        assert!(plan.visual.is_none() && plan.text.is_none());
        assert!(plan.warnings.is_empty());
    }

    #[test]
    fn missing_models_yield_none_rather_than_a_fabricated_vector() {
        let b = bridge();
        // Text and visual embedding with no models present returns None, which
        // keeps the caller on the lexical path.
        assert!(b.embed_document("some text").unwrap().is_none());
        assert!(b.embed_text_query("query").unwrap().is_none());
    }

    #[test]
    fn a_non_image_input_is_an_explicit_error_not_a_silent_none() {
        let b = bridge();
        // A caller error must stay visible rather than being folded into the
        // lexical fallback, or a broken file would look like a missing model.
        let err = b.embed_image(Path::new("/nonexistent.png")).unwrap_err();
        assert_ne!(err.kind, ErrorKind::Unavailable);
        assert!(!err.action.is_empty());
    }

    #[test]
    fn model_root_is_reported() {
        let b = bridge();
        assert!(
            b.model_root().is_absolute()
                || b.model_root().exists()
                || !b.model_root().as_os_str().is_empty()
        );
    }

    #[test]
    fn messages_are_bounded_for_display() {
        let long = "x".repeat(1000);
        let s = shorten(&long);
        assert!(s.chars().count() <= 241);
    }
}
