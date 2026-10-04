//! Engine configuration: external tool paths, model identity, scratch space, bounds.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Image encoding used for sampled frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameFormat {
    /// Lossy JPEG. Smaller on disk, which suits preview thumbnails.
    Jpeg,
    /// Lossless PNG. Larger, useful when frames feed pixel-exact comparison.
    Png,
}

impl FrameFormat {
    /// File extension without the leading dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }

    /// `ffmpeg` codec name for this format.
    fn ffmpeg_codec(self) -> &'static str {
        match self {
            Self::Jpeg => "mjpeg",
            Self::Png => "png",
        }
    }

    /// `ffmpeg` quality handling differs per format.
    pub(crate) fn quality_args(self) -> Vec<String> {
        match self {
            // 2..31, lower is better. 4 is visually clean at thumbnail sizes.
            Self::Jpeg => vec!["-q:v".to_owned(), "4".to_owned()],
            Self::Png => Vec::new(),
        }
    }
}

/// Ceilings applied before and during extraction.
///
/// Cheap checks (input size, probed duration) run before any decode so an
/// oversized file is rejected without allocating a decode buffer for it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaBounds {
    /// Largest accepted source file in bytes.
    pub max_input_bytes: u64,
    /// Largest accepted source duration in seconds.
    pub max_duration_seconds: f64,
    /// Largest accepted 16 kHz mono PCM payload in bytes. 16 kHz mono s16 is 32 000 bytes/s.
    pub max_decoded_audio_bytes: u64,
    /// Largest accepted single frame file in bytes.
    pub max_frame_bytes: u64,
    /// Largest accepted number of transcript segments.
    pub max_segments: usize,
    /// Largest accepted transcript text size in bytes.
    pub max_transcript_bytes: usize,
    /// Largest accepted number of sampled frames.
    pub max_frames: usize,
    /// Largest accepted captured stdout for any tool, in bytes.
    pub max_stdout_bytes: usize,
    /// Largest accepted captured stderr for any tool, in bytes.
    pub max_stderr_bytes: usize,
}

impl Default for MediaBounds {
    /// Defaults sized for local desktop indexing of short user media.
    fn default() -> Self {
        Self {
            max_input_bytes: 4 * 1024 * 1024 * 1024,
            max_duration_seconds: 60.0 * 60.0,
            max_decoded_audio_bytes: 16 * 1024 * 1024 * 1024,
            max_frame_bytes: 8 * 1024 * 1024,
            max_segments: 5_000,
            max_transcript_bytes: 1024 * 1024,
            max_frames: 256,
            max_stdout_bytes: 4 * 1024 * 1024,
            max_stderr_bytes: 64 * 1024,
        }
    }
}

/// Wall-clock budget for a single external process, in milliseconds.
pub const DEFAULT_TOOL_BUDGET_MS: u64 = 10 * 60 * 1000;

/// Configuration for [`crate::MediaEngine`].
#[derive(Debug, Clone, PartialEq)]
pub struct MediaEngineConfig {
    /// `ffmpeg` executable. A bare name is resolved on PATH.
    pub ffmpeg_path: PathBuf,
    /// `ffprobe` executable. A bare name is resolved on PATH.
    pub ffprobe_path: PathBuf,
    /// `whisper-cli` executable. A bare name is resolved on PATH.
    pub whisper_cli_path: PathBuf,
    /// ggml-format speech model for `whisper-cli`.
    pub asr_model_path: PathBuf,
    /// Pinned SHA-256 for [`Self::asr_model_path`]. Verified on every run.
    pub asr_model_sha256: Option<String>,
    /// Directory for intermediate PCM and frame files. Removed after each run.
    pub scratch_dir: PathBuf,
    /// Wall-clock budget per external process.
    pub tool_budget_ms: u64,
    /// Spoken language hint passed to `whisper-cli`.
    pub language: String,
    /// Decoder thread count passed to `whisper-cli`.
    pub asr_threads: u32,
    /// Seconds between sampled frames.
    pub frame_interval_seconds: f64,
    /// Encoding for sampled frames.
    pub frame_format: FrameFormat,
    /// Ceilings applied to every extraction.
    pub bounds: MediaBounds,
}

impl Default for MediaEngineConfig {
    fn default() -> Self {
        Self {
            ffmpeg_path: PathBuf::from("ffmpeg"),
            ffprobe_path: PathBuf::from("ffprobe"),
            whisper_cli_path: PathBuf::from("whisper-cli"),
            asr_model_path: PathBuf::from("ggml-base.en.bin"),
            asr_model_sha256: None,
            scratch_dir: std::env::temp_dir().join("hefty-media"),
            tool_budget_ms: DEFAULT_TOOL_BUDGET_MS,
            language: "en".to_owned(),
            asr_threads: 4,
            frame_interval_seconds: 4.0,
            frame_format: FrameFormat::Jpeg,
            bounds: MediaBounds::default(),
        }
    }
}

impl MediaEngineConfig {
    /// Configuration with a scratch directory and an ASR model, the two values a
    /// caller always knows.
    pub fn new(scratch_dir: impl Into<PathBuf>, asr_model_path: impl Into<PathBuf>) -> Self {
        Self {
            scratch_dir: scratch_dir.into(),
            asr_model_path: asr_model_path.into(),
            ..Self::default()
        }
    }

    /// Pin the expected digest of the ASR model. Verified before transcription.
    #[must_use]
    pub fn with_asr_model_sha256(mut self, sha256: impl Into<String>) -> Self {
        self.asr_model_sha256 = Some(sha256.into());
        self
    }

    /// Override the tool budgets and ceilings.
    #[must_use]
    pub fn with_bounds(mut self, bounds: MediaBounds) -> Self {
        self.bounds = bounds;
        self
    }

    /// Set the frame sampling cadence and encoding.
    #[must_use]
    pub fn with_frame_sampling(mut self, interval_seconds: f64, format: FrameFormat) -> Self {
        self.frame_interval_seconds = interval_seconds;
        self.frame_format = format;
        self
    }

    /// Explicit tool paths, for bundled binaries on a packaged install.
    #[must_use]
    pub fn with_tool_paths(
        mut self,
        ffmpeg: impl Into<PathBuf>,
        ffprobe: impl Into<PathBuf>,
        whisper_cli: impl Into<PathBuf>,
    ) -> Self {
        self.ffmpeg_path = ffmpeg.into();
        self.ffprobe_path = ffprobe.into();
        self.whisper_cli_path = whisper_cli.into();
        self
    }

    /// Paths that must never appear in an error message.
    pub(crate) fn private_paths(&self) -> Vec<&Path> {
        let mut paths = vec![self.asr_model_path.as_path()];
        paths.extend(self.bounds_check_targets());
        paths
    }

    /// Input paths the engine was pointed at, appended by the caller at run time.
    fn bounds_check_targets(&self) -> Vec<&Path> {
        vec![self.scratch_dir.as_path()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_use_public_tool_names() {
        let config = MediaEngineConfig::default();
        assert_eq!(config.ffmpeg_path, Path::new("ffmpeg"));
        assert_eq!(config.ffprobe_path, Path::new("ffprobe"));
        assert_eq!(config.whisper_cli_path, Path::new("whisper-cli"));
    }

    #[test]
    fn frame_format_extensions_and_codecs_differ() {
        assert_eq!(FrameFormat::Jpeg.extension(), "jpg");
        assert_eq!(FrameFormat::Png.extension(), "png");
        assert_ne!(FrameFormat::Jpeg.ffmpeg_codec(), FrameFormat::Png.ffmpeg_codec());
        assert!(!FrameFormat::Jpeg.quality_args().is_empty());
        assert!(FrameFormat::Png.quality_args().is_empty());
    }

    #[test]
    fn builder_records_pinned_digest_and_bounds() {
        let bounds = MediaBounds {
            max_frames: 4,
            ..MediaBounds::default()
        };
        let config = MediaEngineConfig::new("/tmp/scratch", "/tmp/model.bin")
            .with_asr_model_sha256("abc123")
            .with_bounds(bounds)
            .with_frame_sampling(2.0, FrameFormat::Png);
        assert_eq!(config.asr_model_sha256.as_deref(), Some("abc123"));
        assert_eq!(config.bounds.max_frames, 4);
        assert_eq!(config.frame_interval_seconds, 2.0);
        assert_eq!(config.frame_format, FrameFormat::Png);
    }
}