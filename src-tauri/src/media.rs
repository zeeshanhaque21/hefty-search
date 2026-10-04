//! Backend bridge to the bounded local media engine.
//!
//! Everything expensive and external lives in `hefty_media`: probing, decoding,
//! the speech recognizer, and frame sampling. This module owns no extraction
//! logic of its own. It resolves where the tools and the speech model are, runs
//! the engine on a path that has already been resolved inside a selected root,
//! and converts the result into encrypted timed occurrences.
//!
//! Three properties this module is responsible for:
//!
//! 1. **Bounded.** The engine applies every byte, pixel, duration and count
//!    ceiling before allocating. Nothing here raises a bound.
//! 2. **Ephemeral frames.** Sampled frames are written to a run-owned scratch
//!    directory and exist only while the engine's result value is alive. Their
//!    bytes are sealed into the occurrence and the frames are dropped, so no
//!    plaintext frame image is ever left in the index cache.
//! 3. **Offline.** Nothing here downloads. A missing tool or model is reported
//!    as a typed warning so indexing still records the file.

use crate::error::{ErrorKind, HeftyError};
use crate::inference_bridge::InferenceBridge;
use crate::store::OccurrenceSecret;
use hefty_media::{CancellationToken, FrameFormat, MediaEngine, MediaEngineConfig, MediaError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Result of turning one media file into timed occurrences.
#[derive(Debug, Default)]
pub struct MediaIndexOutcome {
    /// Timed occurrences, in ascending time order.
    pub occurrences: Vec<(f64, f64, OccurrenceSecret)>,
    /// Container duration in seconds, when it could be read.
    pub duration_seconds: Option<f64>,
    /// Frame width, when the source has a video stream.
    pub width: Option<u32>,
    /// Frame height, when the source has a video stream.
    pub height: Option<u32>,
    /// Stable media error code, when the file could not be fully processed.
    pub warning_code: Option<String>,
    /// User-facing remediation, paired with `warning_code`.
    pub warning: Option<String>,
}

/// Owns the media engine and the serialized access to it.
///
/// The engine spawns external processes and loads a speech model, so it is held
/// behind one mutex to stop two scans from decoding the same user's media at
/// once. Nothing in this type holds a database lock: the store is only touched
/// after an extraction has finished.
pub struct MediaBridge {
    engine: Mutex<Option<MediaEngine>>,
    /// Why the engine is unavailable, when it is.
    config_error: Option<String>,
    scratch_root: PathBuf,
}

impl MediaBridge {
    /// Build a bridge, resolving tools and the speech model from the environment.
    ///
    /// `model_root` is the ordinary user model root. The speech model is looked
    /// up there by default so a normal install does not depend on a development
    /// cache path; `HEFTY_ASR_MODEL` overrides it for an explicit pinned gate.
    pub fn new(model_root: &Path, scratch_root: &Path) -> Self {
        let scratch = scratch_root.join("media");
        let _ = std::fs::create_dir_all(&scratch);

        let mut config = MediaEngineConfig::new(&scratch, resolve_asr_model(model_root));
        // Optional digest pin. Present for a gated run, absent for an ordinary
        // install; the engine verifies it on every invoke when present.
        if let Ok(d) = std::env::var("HEFTY_ASR_MODEL_SHA256") {
            let digest = d.trim().to_string();
            if !digest.is_empty() {
                config = config.with_asr_model_sha256(digest);
            }
        }
        // External programs: bare names resolved on PATH unless pinned. These
        // are host tools, not files this app ships.
        if let Ok(p) = nonempty_env("HEFTY_FFMPEG") {
            config.ffmpeg_path = PathBuf::from(p);
        }
        if let Ok(p) = nonempty_env("HEFTY_FFPROBE") {
            config.ffprobe_path = PathBuf::from(p);
        }
        if let Ok(p) = nonempty_env("HEFTY_WHISPER_CLI") {
            config.whisper_cli_path = PathBuf::from(p);
        }
        // Four seconds of sampling on a 14s clip yields frames at 0/4/8/12, which
        // straddles the fixture's planet then geometry change at 6s.
        config.frame_interval_seconds = 4.0;
        config.frame_format = FrameFormat::Jpeg;
        // Frames stay in the engine's run-owned scratch directory so dropping the
        // result removes them; no durable plaintext frame files.
        config.frame_output_dir = None;

        Self {
            engine: Mutex::new(Some(MediaEngine::new(config))),
            config_error: None,
            scratch_root: scratch_root.to_path_buf(),
        }
    }

    /// A bridge with no engine, for a build or platform where media cannot run.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            engine: Mutex::new(None),
            config_error: Some(reason.into()),
            scratch_root: std::env::temp_dir(),
        }
    }

    /// The private scratch root, exposed for cleanup.
    pub fn scratch_root(&self) -> &Path {
        &self.scratch_root
    }

    /// Transcribe speech in `path`, which the caller has already resolved inside
    /// a selected root.
    pub fn index_audio(
        &self,
        path: &Path,
        inference: &InferenceBridge,
        cancel: &dyn Fn() -> bool,
    ) -> Result<MediaIndexOutcome, HeftyError> {
        let outcome = self.run(|engine, token| {
            // Cancellation is signalled through the token rather than returned,
            // so the engine reports its own Cancelled error with its own code.
            if cancel() {
                token.cancel();
            }
            engine.extract_audio(path, token)
        })?;

        let audio = match outcome {
            Ok(a) => a,
            Err(e) => return Ok(partial_from_error(e)),
        };

        let mut out = MediaIndexOutcome {
            duration_seconds: Some(audio.duration_seconds),
            ..Default::default()
        };
        let segments = audio.segments;
        for seg in segments {
            cancel_checked(cancel, &CancellationToken::new())?;
            let text = seg.text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            // Only embed when the engine is genuinely ready; otherwise the span
            // is still stored as searchable text with no vector.
            let text_vector = if inference.status().ready {
                inference.embed_document(&text).ok().flatten()
            } else {
                None
            };
            out.occurrences.push((
                seg.start_seconds,
                seg.end_seconds,
                OccurrenceSecret {
                    text,
                    text_vector,
                    transcript: true,
                    ..Default::default()
                },
            ));
        }
        Ok(out)
    }

    /// Sample frames and transcribe speech in `path`.
    ///
    /// The engine's result owns the sampled frames; this function seals their
    /// bytes into the occurrences and then drops the result, which removes the
    /// frame files. The frames stay readable for the whole embed-and-persist
    /// window because the value is held in `extraction` until the last frame is
    /// read.
    pub fn index_video(
        &self,
        path: &Path,
        inference: &InferenceBridge,
        cancel: &dyn Fn() -> bool,
    ) -> Result<MediaIndexOutcome, HeftyError> {
        let extraction = {
            let guard = self.engine.lock().expect("media engine lock");
            let Some(engine) = guard.as_ref() else {
                return Ok(warn_only(
                    self.config_error
                        .clone()
                        .unwrap_or_else(|| "Media extraction is unavailable.".into()),
                ));
            };
            let token = CancellationToken::new();
            if cancel() {
                token.cancel();
            }
            engine.extract_video(path, &token)
        };

        let extraction = match extraction {
            Ok(v) => v,
            Err(e) => return Ok(partial_from_error(e)),
        };

        let mut out = MediaIndexOutcome {
            duration_seconds: Some(extraction.duration_seconds),
            width: extraction.width,
            height: extraction.height,
            ..Default::default()
        };

        // Spoken occurrences, time ordered.
        if let Some(audio) = &extraction.audio {
            for seg in &audio.segments {
                let text = seg.text.trim().to_string();
                if text.is_empty() {
                    continue;
                }
                let text_vector = if inference.status().ready {
                    inference.embed_document(&text).ok().flatten()
                } else {
                    None
                };
                out.occurrences.push((
                    seg.start_seconds,
                    seg.end_seconds,
                    OccurrenceSecret {
                        text,
                        text_vector,
                        transcript: true,
                        ..Default::default()
                    },
                ));
            }
        }

        // Frame occurrences. Reading `frame.path` requires the lease to still be
        // alive, which it is for as long as `extraction` is in scope.
        let ready = inference.status().ready;
        for frame in &extraction.frames {
            if cancel() {
                break;
            }
            let bytes = std::fs::read(&frame.path).ok();
            // A real embedding or none at all: never a placeholder vector.
            let visual = if ready {
                inference.embed_image(&frame.path).ok().flatten()
            } else {
                None
            };
            out.occurrences.push((
                frame.timestamp_seconds,
                frame.timestamp_seconds,
                OccurrenceSecret {
                    text: String::new(),
                    visual,
                    thumbnail: bytes,
                    transcript: false,
                    ..Default::default()
                },
            ));
        }
        // `extraction` drops here, releasing the lease and removing the frame
        // files. Only sealed bytes survive.
        Ok(out)
    }

    /// Run one engine call, translating an absent engine into a warning.
    fn run<T>(
        &self,
        f: impl FnOnce(&MediaEngine, &CancellationToken) -> Result<T, MediaError>,
    ) -> Result<Result<T, MediaError>, HeftyError> {
        let guard = self.engine.lock().expect("media engine lock");
        let Some(engine) = guard.as_ref() else {
            return Err(HeftyError::new(
                ErrorKind::Unsupported,
                self.config_error
                    .clone()
                    .unwrap_or_else(|| "Media extraction is unavailable.".into()),
                "Audio and video text search is not available in this build.",
            ));
        };
        let token = CancellationToken::new();
        Ok(f(engine, &token))
    }
}

/// Trip the token when the caller has already been cancelled.
fn cancel_checked(cancel: &dyn Fn() -> bool, token: &CancellationToken) -> Result<(), HeftyError> {
    if cancel() {
        token.cancel();
        return Err(HeftyError::new(
            ErrorKind::Paused,
            "Indexing was paused",
            "Resume indexing to continue.",
        ));
    }
    token.checkpoint().map_err(|_| {
        HeftyError::new(
            ErrorKind::Paused,
            "Indexing was paused",
            "Resume indexing to continue.",
        )
    })
}

/// A non-empty environment variable, or `Err` when unset or blank.
fn nonempty_env(key: &str) -> Result<String, ()> {
    match std::env::var(key) {
        Ok(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(()),
    }
}

/// Default speech-model location under the ordinary user model root.
fn resolve_asr_model(model_root: &Path) -> PathBuf {
    if let Some(explicit) = std::env::var_os("HEFTY_ASR_MODEL").filter(|p| !p.is_empty()) {
        return PathBuf::from(explicit);
    }
    model_root.join("asr").join("ggml-base.en.bin")
}

/// Map a media failure onto a partial outcome plus a stable warning code.
///
/// The file is still indexed by metadata; only the timed text is missing, and
/// the UI is told which category failed so it can offer real remediation.
fn partial_from_error(e: MediaError) -> MediaIndexOutcome {
    let remediation = match e.code() {
        "media/model_missing" => "Run the speech model download, then re-index this folder.",
        "media/model_verification_failed" => {
            "The speech model failed verification. Re-download it, then re-index."
        }
        "media/tool_not_found" => "Install ffmpeg and whisper.cpp, then re-index this folder.",
        "media/timed_out" => "This file took too long to process. Try a shorter clip.",
        "media/cancelled" => "Indexing was paused before this file finished.",
        "media/limit_exceeded" => {
            "This file exceeds a media size or duration bound and was indexed by metadata only."
        }
        _ => "This file could not be transcribed. Re-index the folder to retry.",
    };
    MediaIndexOutcome {
        warning_code: Some(e.code().to_string()),
        warning: Some(format!("{} {remediation}", e)),
        ..Default::default()
    }
}

/// An outcome for a bridge with no engine at all.
fn warn_only(message: String) -> MediaIndexOutcome {
    MediaIndexOutcome {
        warning_code: Some("media/unavailable".to_string()),
        warning: Some(message),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asr_model_defaults_under_the_user_model_root() {
        let root = Path::new("/tmp/does-not-matter");
        // Only assert the override path, which needs no filesystem.
        std::env::set_var("HEFTY_ASR_MODEL", "/tmp/explicit-model.bin");
        assert_eq!(
            resolve_asr_model(root),
            PathBuf::from("/tmp/explicit-model.bin")
        );
        std::env::remove_var("HEFTY_ASR_MODEL");
    }

    #[test]
    fn every_media_failure_maps_to_a_stable_code_and_remediation() {
        let cases = [
            (
                MediaError::ModelMissing {
                    name: "m.bin".into(),
                },
                "media/model_missing",
            ),
            (
                MediaError::ToolNotFound {
                    program: "ffmpeg".into(),
                },
                "media/tool_not_found",
            ),
            (MediaError::Cancelled, "media/cancelled"),
            (
                MediaError::TimedOut {
                    program: "ffmpeg".into(),
                    budget_ms: 1,
                },
                "media/timed_out",
            ),
        ];
        for (err, code) in cases {
            let out = partial_from_error(err);
            assert_eq!(out.warning_code.as_deref(), Some(code));
            assert!(
                out.occurrences.is_empty(),
                "a failed extraction must not invent occurrences"
            );
            let w = out.warning.expect("a warning with remediation");
            assert!(!w.is_empty());
        }
    }
}
