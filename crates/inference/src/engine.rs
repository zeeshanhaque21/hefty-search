use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use ort::session::Session;
use tokenizers::Tokenizer;

use crate::download;
use crate::error::{ErrorCode, InferenceError};
use crate::manifest::Manifest;
use crate::preprocess;
use crate::session;
use crate::types::ModelStatus;

/// Times a load stage when the test observer is compiled in, and evaluates to the plain call
/// otherwise.
///
/// One macro rather than two copies of `load`: under `cfg(test)` each stage is recorded against a
/// shared clock, and in a release build the arm expands to the bare expression with no observer
/// call at all. Production behaviour is identical either way, and the profiling view cannot drift
/// away from the real path because it *is* the real path.
macro_rules! stage {
    (try $label:expr => $body:expr) => {{
        #[cfg(test)]
        {
            $crate::profile::try_stage($label, || $body)
        }
        #[cfg(not(test))]
        {
            $body
        }
    }};
}

/// ONNX Runtime intra-op thread cap. Bounded so a large model cannot starve the desktop UI.
const MAX_INTRA_THREADS: usize = 4;

/// The SigLIP 2 text tower has only 64 learned position embeddings; the manifest pins the same number.
const SIGLIP_TEXT_MAX_TOKENS: usize = 64;

/// Readiness message while no sessions are loaded.
///
/// Deliberately says nothing about the cache. `status` does not hash it, so any wording implying
/// verification would be a claim it has not checked. `docs/CONTRACTS.md` requires the digests to be
/// reverified on load and forbids hashing the whole cache on a progress poll; missing and corrupt
/// files therefore surface as explicit errors from `load` and `prepare_models`, which do read every
/// byte, rather than as a poll result.
const NOT_LOADED_MESSAGE: &str =
    "Models are not loaded. Prepare models (prepare_models) to verify the cache and activate inference.";

/// Lazily constructed model objects.
///
/// Models are created only by `load`, then reused for every embed call.
pub(crate) struct EngineInner {
    state: Mutex<Option<Loaded>>,
}

/// Everything the four embed calls need, created exactly once by `load`.
struct Loaded {
    vision: Session,
    vision_wants_mask: bool,
    siglip_text: Session,
    siglip_text_wants_mask: bool,
    siglip_tokenizer: Tokenizer,
    text: Session,
    text_wants_mask: bool,
    text_tokenizer: Tokenizer,
}

impl EngineInner {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(None),
        }
    }

    pub(crate) fn status(&self, root: &Path) -> ModelStatus {
        let downloading = download::is_downloading(root);
        let mut status = ModelStatus {
            ready: false,
            downloading,
            progress: 0.0,
            message: String::new(),
        };
        match self.state.lock() {
            // Ready means sessions are loaded in memory. Nothing here reads the model cache.
            Ok(guard) if guard.is_some() => {
                status.ready = true;
                status.message = "visual and text models loaded and ready".to_string();
                return status;
            }
            Ok(_) => {
                status.message = NOT_LOADED_MESSAGE.to_string();
            }
            // A poisoned lock means an earlier panic left the state unknowable. Report not-ready and
            // the restart action; never fall through to anything that could report ready.
            Err(_) => {
                status.message =
                    "inference state was poisoned by an earlier failure; restart the application"
                        .to_string();
            }
        }
        if downloading {
            // A download in flight is the actionable next step, and it must not read as though the
            // cache were complete or verified. `progress` stays 0 here because the live fraction is
            // reported through `prepare_models`' own progress callback.
            status.message = format!(
                "{NOT_LOADED_MESSAGE} A download is in progress; wait for it to finish before loading."
            );
        }
        status
    }

    pub(crate) fn load(&self, root: &Path, manifest: &Manifest) -> Result<(), InferenceError> {
        // Verify before touching ONNX Runtime: a corrupt cache must never reach a session.
        stage!(try "verify_all" => download::verify_all(root, manifest))?;

        let mut guard = self.lock()?;
        if guard.is_some() {
            return Ok(());
        }

        let visual_dir = root.join(&manifest.visual.directory);
        let text_dir = root.join(&manifest.text.directory);
        let threads = available_threads();

        let vision = stage!(try "session:vision" => {
            session::open_session(
                &visual_dir.join("vision_model.onnx"),
                &format!("{} vision tower", manifest.visual.id),
                threads,
            )
        })?;
        let vision_wants_mask = session::declares_input(&vision, "attention_mask");
        let siglip_text = stage!(try "session:siglip_text" => {
            session::open_session(
                &visual_dir.join("text_model.onnx"),
                &format!("{} text tower", manifest.visual.id),
                threads,
            )
        })?;
        let siglip_text_wants_mask = session::declares_input(&siglip_text, "attention_mask");
        let siglip_tokenizer = stage!(try "tokenizer:siglip" => {
            load_tokenizer(
                &visual_dir.join("tokenizer.json"),
                &format!("{} tokenizer", manifest.visual.id),
            )
        })?;
        let text = stage!(try "session:text" => {
            session::open_session(
                &text_dir.join("model.onnx"),
                &format!("{} encoder", manifest.text.id),
                threads,
            )
        })?;
        let text_wants_mask = session::declares_input(&text, "attention_mask");
        let text_tokenizer = stage!(try "tokenizer:text" => {
            load_tokenizer(
                &text_dir.join("tokenizer.json"),
                &format!("{} tokenizer", manifest.text.id),
            )
        })?;

        *guard = Some(Loaded {
            vision,
            vision_wants_mask,
            siglip_text,
            siglip_text_wants_mask,
            siglip_tokenizer,
            text,
            text_wants_mask,
            text_tokenizer,
        });
        Ok(())
    }

    pub(crate) fn embed_image(
        &self,
        manifest: &Manifest,
        path: &Path,
    ) -> Result<Vec<f32>, InferenceError> {
        let spec_image = manifest.visual.image.as_ref().ok_or_else(|| {
            InferenceError::new(
                ErrorCode::ManifestInvalid,
                "visual model spec has no image preprocessing block",
            )
        })?;
        let pixels = preprocess::load_image_tensor(path, spec_image)?;
        let shape = preprocess::tensor_shape(spec_image);
        let what = format!("{} vision tower", manifest.visual.id);

        let mut guard = self.lock()?;
        let loaded = guard.as_mut().ok_or_else(not_loaded)?;
        let tensor = session::f32_tensor("pixel_values", shape, pixels)?;
        // Some exports carry a mask for images too; feed it only when the graph declares it.
        let mut inputs = vec![("pixel_values", tensor)];
        if loaded.vision_wants_mask {
            let side = spec_image.width as usize;
            let mask = vec![1i64; side * side];
            inputs.push((
                "attention_mask",
                session::i64_tensor("attention_mask", 1, mask.len(), mask)?,
            ));
        }
        let raw = session::run_named_f32(&mut loaded.vision, &what, inputs, "pooler_output")?;
        let vector = check_dim(raw, manifest.visual.embedding_dim, "image embedding")?;
        download::normalize_checked(vector, "image embedding")
    }

    pub(crate) fn embed_visual_query(
        &self,
        _root: &Path,
        manifest: &Manifest,
        text: &str,
    ) -> Result<Vec<f32>, InferenceError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(InferenceError::new(
                ErrorCode::EmptyInput,
                "visual query text is empty; enter at least one non-space character",
            ));
        }
        let max_len = manifest
            .visual
            .max_sequence_length
            .clamp(1, SIGLIP_TEXT_MAX_TOKENS);
        let what = format!("{} text tower", manifest.visual.id);
        let mut guard = self.lock()?;
        let loaded = guard.as_mut().ok_or_else(not_loaded)?;
        let mut tokenizer = loaded.siglip_tokenizer.clone();
        // SigLIP's text tower is trained on lowercased captions.
        let (ids, mask) = encode_with(
            &mut tokenizer,
            &text.to_lowercase(),
            max_len,
            "visual query",
        )?;
        let mut inputs = vec![(
            "input_ids",
            session::i64_tensor("input_ids", 1, ids.len(), ids)?,
        )];
        if loaded.siglip_text_wants_mask {
            inputs.push((
                "attention_mask",
                session::i64_tensor("attention_mask", 1, mask.len(), mask)?,
            ));
        }
        let raw = session::run_named_f32(&mut loaded.siglip_text, &what, inputs, "pooler_output")?;
        let vector = check_dim(raw, manifest.visual.embedding_dim, "visual query embedding")?;
        download::normalize_checked(vector, "visual query embedding")
    }

    pub(crate) fn embed_text_query(
        &self,
        _root: &Path,
        manifest: &Manifest,
        text: &str,
    ) -> Result<Vec<f32>, InferenceError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(InferenceError::new(
                ErrorCode::EmptyInput,
                "text query is empty; enter at least one non-space character",
            ));
        }
        // The prefix is part of training, not an option. Documents never get it.
        let prefixed = format!("{}{}", manifest.text.query_prefix, text);
        self.embed_pooled(manifest, &prefixed, "text query embedding")
    }

    pub(crate) fn embed_document(
        &self,
        _root: &Path,
        manifest: &Manifest,
        text: &str,
    ) -> Result<Vec<f32>, InferenceError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(InferenceError::new(
                ErrorCode::EmptyInput,
                "document text is empty; extract text before embedding",
            ));
        }
        self.embed_pooled(manifest, text, "document embedding")
    }

    fn embed_pooled(
        &self,
        manifest: &Manifest,
        text: &str,
        what: &str,
    ) -> Result<Vec<f32>, InferenceError> {
        let max_len = manifest.text.max_sequence_length;
        let model = format!("{} encoder", manifest.text.id);
        let mut guard = self.lock()?;
        let loaded = guard.as_mut().ok_or_else(not_loaded)?;
        let mut tokenizer = loaded.text_tokenizer.clone();
        let (ids, mask) = encode_with(&mut tokenizer, text, max_len, what)?;
        let mut inputs = vec![(
            "input_ids",
            session::i64_tensor("input_ids", 1, ids.len(), ids)?,
        )];
        if loaded.text_wants_mask {
            inputs.push((
                "attention_mask",
                session::i64_tensor("attention_mask", 1, mask.len(), mask)?,
            ));
        }
        let raw = session::run_named_f32(&mut loaded.text, &model, inputs, "sentence_embedding")?;
        let vector = check_dim(raw, manifest.text.embedding_dim, what)?;
        download::normalize_checked(vector, what)
    }

    fn lock(&self) -> Result<MutexGuard<'_, Option<Loaded>>, InferenceError> {
        self.state.lock().map_err(|_| {
            InferenceError::new(
                ErrorCode::Runtime,
                "inference engine state was poisoned by an earlier panic",
            )
        })
    }
}

fn not_loaded() -> InferenceError {
    InferenceError::new(
        ErrorCode::NotLoaded,
        "models are not loaded; call load (after prepare_models) before embedding",
    )
}

/// Encodes `text`, truncating at `max_len`, returning ids and an all-ones attention mask.
///
/// # Errors
/// Returns [`ErrorCode::EmptyInput`] when tokenization yields nothing and
/// [`ErrorCode::ManifestInvalid`] when the token budget is zero.
fn encode_with(
    tokenizer: &mut Tokenizer,
    text: &str,
    max_len: usize,
    what: &str,
) -> Result<(Vec<i64>, Vec<i64>), InferenceError> {
    if max_len == 0 {
        return Err(InferenceError::new(
            ErrorCode::ManifestInvalid,
            format!("{what} has a zero token budget"),
        ));
    }
    let encoding = tokenizer.encode(text, false).map_err(|e| {
        InferenceError::new(
            ErrorCode::EmptyInput,
            format!("cannot tokenize {what}: {e}"),
        )
    })?;
    let mut ids: Vec<i64> = encoding.get_ids().iter().map(|&id| i64::from(id)).collect();
    if ids.is_empty() {
        return Err(InferenceError::new(
            ErrorCode::EmptyInput,
            format!("{what} produced no tokens after tokenization"),
        ));
    }
    // Explicit truncation: the model has only max_len learned positions.
    ids.truncate(max_len);
    let mask = vec![1i64; ids.len()];
    Ok((ids, mask))
}

/// Checks the output length against the pinned dimension.
fn check_dim(raw: Vec<f32>, expected: usize, what: &str) -> Result<Vec<f32>, InferenceError> {
    if raw.len() != expected {
        return Err(InferenceError::new(
            ErrorCode::UnexpectedModelOutput,
            format!(
                "{what} produced {} values but the pinned manifest declares {expected}. The downloaded export does not match the manifest.",
                raw.len()
            ),
        ));
    }
    Ok(raw)
}

fn load_tokenizer(path: &Path, what: &str) -> Result<Tokenizer, InferenceError> {
    Tokenizer::from_file(path).map_err(|e| {
        InferenceError::new(
            ErrorCode::ModelUnreadable,
            format!(
                "cannot load {what} from {}: {e}. Re-run prepare_models; if the digest verifies, the file is not a Hugging Face tokenizer.json",
                path.display()
            ),
        )
    })
}

fn available_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, MAX_INTRA_THREADS)
}
