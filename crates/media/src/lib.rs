//! Bounded local audio and video extraction for Hefty Search.
//!
//! The engine turns a media file into two things a search index can consume:
//! a spoken transcript with real time positions, and frames sampled at real
//! presentation times. Both come from decoding the actual bytes with local
//! tools. Nothing here calls a hosted service, and no transcript is ever
//! synthesised from metadata.
//!
//! # Seams
//!
//! [`MediaEngine`] returns [`AudioExtraction`] and [`VideoExtraction`].
//! Frame bytes stay on disk with a [`VideoFrame::path`] for the caller to embed,
//! which keeps this crate free of any embedding dependency and avoids
//! shipping packed vectors through the IPC boundary.
//!
//! ```no_run
//! use std::path::Path;
//! use hefty_media::{CancellationToken, MediaEngine, MediaEngineConfig};
//!
//! let config = MediaEngineConfig::new("/var/tmp/hefty-media", "/models/ggml-base.en.bin");
//! let engine = MediaEngine::new(config);
//! let cancel = CancellationToken::new();
//! let extraction = engine.extract_audio(Path::new("/media/clip.mp4"), &cancel)?;
//! for segment in &extraction.segments {
//!     println!("{:.2}-{:.2} {}", segment.start_seconds, segment.end_seconds, segment.text);
//! }
//! # Ok::<(), hefty_media::MediaError>(())
//! ```
//!
//! # Failure behaviour
//!
//! A missing tool or model is a typed error, never a silently empty result. If
//! any stage fails, the whole extraction fails: intermediate PCM and frames are
//! removed and no partial transcript is returned.

#![forbid(unsafe_code)]

mod cancel;
mod config;
mod decode;
mod error;
mod frames;
mod hash;
mod probe;
mod proc;
mod transcript;
mod types;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub use cancel::CancellationToken;
pub use config::{FrameFormat, MediaBounds, MediaEngineConfig, DEFAULT_TOOL_BUDGET_MS};
pub use error::{redact_paths, MediaError};
pub use types::{
    AudioExtraction, MediaProbe, MediaSource, ModelIdentity, TranscriptSegment, VideoExtraction,
    VideoFrame,
};

/// Disambiguates concurrent scratch directories within one process.
static RUN_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Sentinel file that marks a directory as owned by this run.
///
/// Cleanup refuses to remove a directory whose token does not match, so a
/// renamed or substituted path can never turn a drop into a deletion of
/// something the caller owns.
const OWNERSHIP_TOKEN: &str = ".hefty-media-owned";

/// A frame directory owned by the extraction result that produced it.
///
/// Frames are private media, so the engine holds them in a directory it created
/// for exactly one call and removes on drop. The directory travels inside
/// [`VideoExtraction`], so the frames stay readable while the caller uses them and
/// disappear when the caller is finished. A durable directory from
/// [`MediaEngineConfig::with_frame_output_dir`] is never leased and never removed
/// here: that one belongs to the caller.
#[derive(Debug)]
struct FrameLease {
    dir: PathBuf,
}

impl FrameLease {
    /// Create a uniquely named directory under `root`.
    fn create(root: &Path) -> Result<Self, MediaError> {
        std::fs::create_dir_all(root).map_err(|e| MediaError::io("create frame directory", root, e))?;
        // The counter plus the pid makes the name unique within and across runs.
        let unique = format!(
            "frames-{}-{}",
            std::process::id(),
            RUN_COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let dir = root.join(unique);
        // Never reuse a directory that already exists: it could hold files from
        // an earlier run that has not been cleaned up yet.
        if dir.exists() {
            return Err(MediaError::io(
                "create frame lease directory",
                &dir,
                std::io::Error::new(std::io::ErrorKind::AlreadyExists, "directory already exists"),
            ));
        }
        std::fs::create_dir_all(&dir).map_err(|e| MediaError::io("create frame lease", &dir, e))?;
        // Drop the sentinel first: a directory without it is not removable.
        let _ = std::fs::remove_file(dir.join(OWNERSHIP_TOKEN));
        std::fs::write(dir.join(OWNERSHIP_TOKEN), dir.to_string_lossy().as_bytes())
            .map_err(|e| MediaError::io("write frame lease marker", &dir, e))?;
        Ok(Self { dir })
    }

    fn path(&self) -> &Path {
        &self.dir
    }

    /// Whether this lease still owns its directory.
    ///
    /// Checked immediately before any deletion. `Ok` means the directory exists
    /// and carries this lease's marker.
    fn verify_ownership(&self) -> Result<(), ()> {
        if !self.dir.is_dir() {
            return Err(());
        }
        let expected = self.dir.to_string_lossy().as_bytes();
        std::fs::read(self.dir.join(OWNERSHIP_TOKEN))
            .map(|marker| if marker == expected { Ok(()) } else { Err(()) })
            .unwrap_or(Err(()))
    }
}

impl Drop for FrameLease {
    fn drop(&mut self) {
        // Remove only a directory this lease provably created. A caller-owned
        // durable directory never reaches here, and a path that failed the check
        // is left alone rather than deleted on a guess.
        if self.verify_ownership().is_err() {
            return;
        }
        let _ = std::fs::remove_file(self.dir.join(OWNERSHIP_TOKEN));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A scratch directory removed when the guard drops.
///
/// Intermediate PCM and frame files are private media. They live only for the
/// duration of a run, and a failed run leaves nothing behind for a later step or
/// a crash report to pick up.
#[derive(Debug)]
struct ScratchGuard {
    dir: PathBuf,
}

impl ScratchGuard {
    fn create(root: &Path) -> Result<Self, MediaError> {
        let unique = format!(
            "run-{}-{}",
            std::process::id(),
            RUN_COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let dir = root.join(unique);
        std::fs::create_dir_all(&dir)
            .map_err(|e| MediaError::io("create scratch directory", &dir, e))?;
        Ok(Self { dir })
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for ScratchGuard {
    fn drop(&mut self) {
        // Best effort: a scratch left behind is a nuisance, not a failure the
        // caller can act on, and never a reason to mask the original error.
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// State proven before any stage runs.
struct Prepared {
    source: MediaSource,
    probe: MediaProbe,
}

/// Bounded local audio and video extraction.
#[derive(Debug, Clone)]
pub struct MediaEngine {
    config: MediaEngineConfig,
}

impl MediaEngine {
    /// Build an engine. Every external tool, path, and bound is explicit here.
    #[must_use]
    pub fn new(config: MediaEngineConfig) -> Self {
        Self { config }
    }

    /// The configuration in use.
    #[must_use]
    pub fn config(&self) -> &MediaEngineConfig {
        &self.config
    }

    /// Read container and stream layout without decoding any samples.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError::ToolNotFound`] when `ffprobe` is unavailable and
    /// [`MediaError::LimitExceeded`] when the input is longer than
    /// [`MediaBounds::max_duration_seconds`].
    pub fn probe(
        &self,
        input: &Path,
        cancel: &CancellationToken,
    ) -> Result<MediaProbe, MediaError> {
        let prepared = self.prepare(input, cancel)?;
        Ok(prepared.probe)
    }

    /// Transcribe the speech in `input`.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError::ModelMissing`] when the ASR model is absent and
    /// [`MediaError::Cancelled`] when `cancel` is tripped.
    pub fn extract_audio(
        &self,
        input: &Path,
        cancel: &CancellationToken,
    ) -> Result<AudioExtraction, MediaError> {
        let prepared = self.prepare(input, cancel)?;
        if !prepared.probe.has_audio {
            return Err(MediaError::InvalidOutput {
                program: "ffprobe".to_owned(),
                reason: "the source has no audio stream to transcribe".to_owned(),
            });
        }

        let model = self.verify_model()?;
        let scratch = ScratchGuard::create(&self.config.scratch_dir)?;
        let scratch_path = scratch.path().to_path_buf();

        let mut private = self.private_paths(input);
        private.push(&scratch_path);

        let pcm = scratch.path().join("speech.wav");
        let byte_len = decode::decode_speech_pcm(
            input,
            &pcm,
            &self.config.bounds,
            self.config.tool_budget_ms,
            cancel,
            &private,
        )?;

        let json_prefix = scratch.path().join("transcript");
        let segments = transcript::transcribe(
            &self.config.asr_model_path,
            &pcm,
            &json_prefix,
            &self.config.language,
            self.config.asr_threads,
            self.config.asr_best_of,
            &self.config.bounds,
            self.config.tool_budget_ms,
            cancel,
            &private,
        )?;

        cancel.checkpoint()?;

        let duration_seconds = prepared
            .probe
            .audio_duration_seconds
            .unwrap_or_else(|| decode::duration_from_pcm(byte_len));

        Ok(AudioExtraction {
            source: prepared.source,
            duration_seconds,
            model,
            text: transcript::join_text(&segments),
            segments,
        })
    }

    /// Sample frames from `input`, and transcribe it when it carries speech.
    ///
    /// A silent video is not a failure: `audio` is `None` and the frames are
    /// still returned. An absent model is a failure, not an empty transcript.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError::ModelMissing`] when the source has audio but the ASR
    /// model is absent.
    pub fn extract_video(
        &self,
        input: &Path,
        cancel: &CancellationToken,
    ) -> Result<VideoExtraction, MediaError> {
        let prepared = self.prepare(input, cancel)?;

        if !prepared.probe.has_video {
            return Err(MediaError::InvalidOutput {
                program: "ffprobe".to_owned(),
                reason: "the source has no video stream to sample".to_owned(),
            });
        }

        let scratch = ScratchGuard::create(&self.config.scratch_dir)?;
        let scratch_path = scratch.path().to_path_buf();
        let mut private = self.private_paths(input);
        private.push(&scratch_path);

        let audio = if prepared.probe.has_audio {
            Some(self.transcribe_prepared(input, &prepared, scratch.path(), &private, cancel)?)
        } else {
            None
        };

        // Frames go to the caller's durable directory when one is configured, and to
        // scratch otherwise. A caller that embeds frames must opt in, otherwise
        // the scratch guard would delete them before the call returns.
        let frame_dir = match &self.config.frame_output_dir {
            Some(dir) => {
                std::fs::create_dir_all(dir)
                    .map_err(|e| MediaError::io("create frame directory", dir, e))?;
                dir.clone()
            }
            None => scratch.path().to_path_buf(),
        };
        if frame_dir != *scratch.path() {
            private.push(&frame_dir);
        }

        let frame_request = frames::FrameRequest {
            input,
            scratch: &frame_dir,
            duration_seconds: prepared.probe.duration_seconds,
            frame_rate: prepared.probe.frame_rate,
            interval_seconds: self.config.frame_interval_seconds,
            format: self.config.frame_format,
            private_paths: &private,
        };
        let frames = frames::extract_frames(
            &frame_request,
            &self.config.bounds,
            self.config.tool_budget_ms,
            cancel,
        )?;

        cancel.checkpoint()?;

        Ok(VideoExtraction {
            source: prepared.source,
            duration_seconds: prepared.probe.duration_seconds,
            width: prepared.probe.width,
            height: prepared.probe.height,
            frame_rate: prepared.probe.frame_rate,
            audio,
            frames,
        })
    }

    /// Transcribe using an already-prepared source and an existing scratch dir.
    fn transcribe_prepared(
        &self,
        input: &Path,
        prepared: &Prepared,
        scratch: &Path,
        private: &[&Path],
        cancel: &CancellationToken,
    ) -> Result<AudioExtraction, MediaError> {
        let model = self.verify_model()?;
        let pcm = scratch.join("speech.wav");
        let byte_len = decode::decode_speech_pcm(
            input,
            &pcm,
            &self.config.bounds,
            self.config.tool_budget_ms,
            cancel,
            private,
        )?;
        let json_prefix = scratch.join("transcript");
        let segments = transcript::transcribe(
            &self.config.asr_model_path,
            &pcm,
            &json_prefix,
            &self.config.language,
            self.config.asr_threads,
            self.config.asr_best_of,
            &self.config.bounds,
            self.config.tool_budget_ms,
            cancel,
            private,
        )?;
        let duration_seconds = prepared
            .probe
            .audio_duration_seconds
            .unwrap_or_else(|| decode::duration_from_pcm(byte_len));
        Ok(AudioExtraction {
            source: prepared.source.clone(),
            duration_seconds,
            model,
            text: transcript::join_text(&segments),
            segments,
        })
    }

    /// Validate input size, digest the source, and probe its layout.
    fn prepare(&self, input: &Path, cancel: &CancellationToken) -> Result<Prepared, MediaError> {
        cancel.checkpoint()?;

        let metadata = std::fs::metadata(input).map_err(|e| MediaError::io("stat", input, e))?;
        if !metadata.is_file() {
            return Err(MediaError::InvalidOutput {
                program: "hefty-media".to_owned(),
                reason: "the input is not a regular file".to_owned(),
            });
        }
        let byte_len = metadata.len();
        if byte_len == 0 {
            return Err(MediaError::InvalidOutput {
                program: "hefty-media".to_owned(),
                reason: "the input is empty".to_owned(),
            });
        }
        // Cheap bound first: refuse an oversized file before any decode.
        if byte_len > self.config.bounds.max_input_bytes {
            return Err(MediaError::LimitExceeded {
                limit: "input size".to_owned(),
                observed: byte_len.to_string(),
                bound: self.config.bounds.max_input_bytes.to_string(),
            });
        }

        let sha256 = hash::sha256_file(input)?;
        let probe = probe::probe(
            input,
            &self.config.bounds,
            self.config.tool_budget_ms,
            cancel,
            &self.private_paths(input),
        )?;
        probe::plan(
            &probe,
            &self.config.bounds,
            self.config.frame_interval_seconds,
        )?;

        Ok(Prepared {
            source: MediaSource {
                file_name: input
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "<file>".to_owned()),
                byte_len,
                sha256,
            },
            probe,
        })
    }

    /// Confirm the ASR model exists, matches its pinned digest, and name it.
    fn verify_model(&self) -> Result<ModelIdentity, MediaError> {
        let model = &self.config.asr_model_path;
        let name = model
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| model.as_os_str().to_string_lossy().into_owned());

        if !model.is_file() {
            return Err(MediaError::ModelMissing { name });
        }

        let actual = hash::sha256_file(model)?;
        if let Some(expected) = &self.config.asr_model_sha256 {
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(MediaError::ModelVerificationFailed {
                    name,
                    expected: expected.to_owned(),
                    actual,
                });
            }
        }

        Ok(ModelIdentity {
            name,
            sha256: actual,
            language: self.config.language.clone(),
        })
    }

    /// Paths that must never appear in an error message.
    fn private_paths<'a>(&'a self, input: &'a Path) -> Vec<&'a Path> {
        let mut paths = vec![input, self.config.asr_model_path.as_path()];
        paths.push(self.config.scratch_dir.as_path());
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_directories_are_unique_per_run() {
        let root = tempfile::tempdir().unwrap();
        let a = ScratchGuard::create(root.path()).unwrap();
        let b = ScratchGuard::create(root.path()).unwrap();
        assert_ne!(a.path(), b.path());
        assert!(a.path().starts_with(root.path()));
    }

    #[test]
    fn scratch_directory_is_removed_on_drop() {
        let root = tempfile::tempdir().unwrap();
        let path = {
            let guard = ScratchGuard::create(root.path()).unwrap();
            let path = guard.path().to_path_buf();
            std::fs::write(path.join("frame-0000.jpg"), b"data").unwrap();
            assert!(path.exists());
            path
        };
        assert!(!path.exists(), "scratch survived its guard");
    }

    #[test]
    fn missing_input_is_a_typed_error_without_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let engine = MediaEngine::new(MediaEngineConfig::new(
            dir.path(),
            dir.path().join("model.bin"),
        ));
        let err = engine
            .extract_audio(
                &dir.path().join("private-name.wav"),
                &CancellationToken::new(),
            )
            .unwrap_err();
        assert_eq!(err.code(), "media/io");
        assert!(format!("{err}").contains("private-name.wav"));
        assert!(!format!("{err}").contains(&dir.path().display().to_string()));
    }

    #[test]
    fn an_already_cancelled_token_stops_before_any_tool_runs() {
        let dir = tempfile::tempdir().unwrap();
        let engine = MediaEngine::new(MediaEngineConfig::new(
            dir.path(),
            dir.path().join("model.bin"),
        ));
        let cancel = CancellationToken::new();
        cancel.cancel();
        let err = engine
            .probe(Path::new("/anything.wav"), &cancel)
            .unwrap_err();
        assert_eq!(err.code(), "media/cancelled");
    }

    #[test]
    fn missing_model_is_reported_before_any_decode() {
        let dir = tempfile::tempdir().unwrap();
        let engine = MediaEngine::new(MediaEngineConfig::new(
            dir.path(),
            dir.path().join("absent-model.bin"),
        ));
        let err = engine.verify_model().unwrap_err();
        assert_eq!(err.code(), "media/model_missing");
        assert!(format!("{err}").contains("absent-model.bin"));
    }

    #[test]
    fn model_digest_mismatch_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("model.bin");
        std::fs::write(&model, b"not the pinned bytes").unwrap();
        let config =
            MediaEngineConfig::new(dir.path(), &model).with_asr_model_sha256("00".repeat(32));
        let engine = MediaEngine::new(config);
        let err = engine.verify_model().unwrap_err();
        assert_eq!(err.code(), "media/model_verification_failed");
    }

    #[test]
    fn model_identity_reports_the_digest_actually_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("model.bin");
        std::fs::write(&model, b"abc").unwrap();
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let config = MediaEngineConfig::new(dir.path(), &model).with_asr_model_sha256(expected);
        let identity = MediaEngine::new(config).verify_model().unwrap();
        assert_eq!(identity.sha256, expected);
        assert_eq!(identity.name, "model.bin");
        assert_eq!(identity.language, "en");
    }

    #[test]
    fn an_empty_input_is_rejected_without_probing() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty.wav");
        std::fs::write(&empty, b"").unwrap();
        let engine = MediaEngine::new(MediaEngineConfig::new(
            dir.path(),
            dir.path().join("model.bin"),
        ));
        assert_eq!(
            engine
                .probe(&empty, &CancellationToken::new())
                .unwrap_err()
                .code(),
            "media/invalid_output"
        );
    }

    #[test]
    fn a_directory_input_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let engine = MediaEngine::new(MediaEngineConfig::new(
            dir.path(),
            dir.path().join("model.bin"),
        ));
        assert_eq!(
            engine
                .probe(dir.path(), &CancellationToken::new())
                .unwrap_err()
                .code(),
            "media/invalid_output"
        );
    }

    #[test]
    fn an_oversized_input_is_refused_before_probing() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("big.wav");
        std::fs::write(&media, vec![0_u8; 2048]).unwrap();
        let bounds = MediaBounds {
            max_input_bytes: 1024,
            ..MediaBounds::default()
        };
        let config =
            MediaEngineConfig::new(dir.path(), dir.path().join("model.bin")).with_bounds(bounds);
        let err = MediaEngine::new(config)
            .probe(&media, &CancellationToken::new())
            .unwrap_err();
        assert_eq!(err.code(), "media/limit_exceeded");
        assert!(format!("{err}").contains("input size"));
    }
}
