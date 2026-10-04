//! Serializable extraction results.
//!
//! Field names are camelCase for the IPC boundary. Anything that would leak a
//! filesystem layout is either reduced to a file name or skipped during
//! serialization: a result can cross into the UI without dragging personal
//! directory structure along with it.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Identity of the input, proven by digest rather than by path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSource {
    /// File name only. The containing directory is never exposed.
    pub file_name: String,
    /// Source size in bytes.
    pub byte_len: u64,
    /// SHA-256 of the source bytes.
    pub sha256: String,
}

/// Identity of the speech model that produced a transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelIdentity {
    /// Model file name.
    pub name: String,
    /// SHA-256 computed over the model bytes actually loaded.
    pub sha256: String,
    /// Language hint handed to the recognizer.
    pub language: String,
}

/// One recognized span, positioned in the source timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSegment {
    /// Span start in seconds from the start of the source.
    pub start_seconds: f64,
    /// Span end in seconds from the start of the source.
    pub end_seconds: f64,
    /// Recognized text for the span.
    pub text: String,
}

/// Transcription of a speech-bearing source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioExtraction {
    /// Input identity.
    pub source: MediaSource,
    /// Speech-bearing stream duration in seconds.
    pub duration_seconds: f64,
    /// Model that produced the transcript.
    pub model: ModelIdentity,
    /// Recognized spans in ascending time order.
    pub segments: Vec<TranscriptSegment>,
    /// All recognized text joined in time order.
    pub text: String,
}

/// One sampled frame, positioned at an actual frame presentation time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoFrame {
    /// Zero-based position in the sampled sequence.
    pub index: u32,
    /// Presentation time of the frame in seconds, snapped to the frame grid.
    pub timestamp_seconds: f64,
    /// Frame file name inside the run scratch directory.
    pub file_name: String,
    /// Encoded frame size in bytes.
    pub byte_len: u64,
    /// Absolute frame path. Skipped when serializing so it cannot reach the UI.
    #[serde(skip)]
    pub path: PathBuf,
}

/// Frame sampling plus speech from a video source.
///
/// # Frame lifetime
///
/// Without [`crate::MediaEngineConfig::with_frame_output_dir`] the sampled frames
/// live in a directory this result owns. [`VideoFrame::path`] stays readable for
/// as long as this value is alive, so a caller can embed the frames directly, and
/// the directory is removed when the last clone is dropped. Every clone shares one
/// lease, so holding a clone keeps the frames on disk.
///
/// With `with_frame_output_dir` the frames live in that directory instead, which
/// this type never removes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoExtraction {
    /// Input identity.
    pub source: MediaSource,
    /// Container duration in seconds.
    pub duration_seconds: f64,
    /// Video stream width, when a video stream exists.
    pub width: Option<u32>,
    /// Video stream height, when a video stream exists.
    pub height: Option<u32>,
    /// Video stream frame rate, when a video stream exists.
    pub frame_rate: Option<f64>,
    /// Speech transcript, absent when the source has no audio stream.
    pub audio: Option<AudioExtraction>,
    /// Sampled frames in ascending time order.
    pub frames: Vec<VideoFrame>,
    /// Lease over engine-owned frame files. `None` when the frames were written to
    /// a caller-owned durable directory.
    ///
    /// Never serialized: it is process-local filesystem ownership, not data.
    #[serde(skip, default)]
    pub(crate) lease: Option<std::sync::Arc<crate::lease::FrameLease>>,
}

/// Container and stream layout, read without decoding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaProbe {
    /// Container duration in seconds.
    pub duration_seconds: f64,
    /// Whether an audio stream is present.
    pub has_audio: bool,
    /// Whether a video stream is present.
    pub has_video: bool,
    /// Audio stream duration, when present.
    pub audio_duration_seconds: Option<f64>,
    /// Video stream duration, when present.
    pub video_duration_seconds: Option<f64>,
    /// Video stream width, when present.
    pub width: Option<u32>,
    /// Video stream height, when present.
    pub height: Option<u32>,
    /// Video stream frame rate, when present.
    pub frame_rate: Option<f64>,
}

/// Stream layout limited to what the bounds admit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProbeDecision {
    /// Whether a speech transcript should be attempted.
    pub want_audio: bool,
    /// Whether frame sampling should be attempted.
    pub want_video: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_frame_serialization_omits_the_absolute_path() {
        let frame = VideoFrame {
            index: 0,
            timestamp_seconds: 2.0,
            file_name: "frame-000.jpg".to_owned(),
            byte_len: 1024,
            path: PathBuf::from("/home/alice/secret/dir/frame-000.jpg"),
        };
        let json = serde_json::to_string(&frame).unwrap();
        assert!(!json.contains("/home/alice"), "path leaked: {json}");
        assert!(!json.contains("secret"));
        assert!(json.contains("frame-000.jpg"));
        assert!(json.contains("\"timestampSeconds\":2.0"));
    }

    /// Build a minimal result carrying a lease, for serialization tests.
    fn sample_result() -> VideoExtraction {
        VideoExtraction {
            source: MediaSource {
                file_name: "clip.mp4".to_owned(),
                byte_len: 100,
                sha256: "ab".repeat(32),
            },
            duration_seconds: 14.0,
            width: Some(720),
            height: Some(720),
            frame_rate: Some(10.0),
            audio: None,
            frames: vec![VideoFrame {
                index: 0,
                timestamp_seconds: 0.0,
                file_name: "frame-0000.jpg".to_owned(),
                byte_len: 1024,
                path: std::path::PathBuf::from("/private/frames-1-0/frame-0000.jpg"),
            }],
            lease: None,
        }
    }

    #[test]
    fn video_extraction_serialization_omits_the_lease_and_the_path() {
        let json = serde_json::to_string(&sample_result()).unwrap();
        assert!(
            !json.contains("lease"),
            "lease leaked into serialized data: {json}"
        );
        assert!(!json.contains("/private/"), "absolute path leaked: {json}");
        assert!(json.contains("\"timestampSeconds\":0.0"));
    }

    #[test]
    fn a_deserialized_result_carries_no_lease_and_no_frame_paths() {
        let json = serde_json::to_string(&sample_result()).unwrap();
        let back: VideoExtraction = serde_json::from_str(&json).unwrap();
        assert!(
            back.lease.is_none(),
            "deserializing must not conjure a lease"
        );
        // Fields that cross the wire round-trip exactly.
        assert_eq!(back.frames[0].file_name, "frame-0000.jpg");
        assert_eq!(back.frames[0].byte_len, 1024);
        assert_eq!(back.duration_seconds, 14.0);
        // A frame path is only meaningful in the process that owns the lease, so
        // it must not survive the wire.
        assert!(
            back.frames[0].path.as_os_str().is_empty(),
            "a frame path appeared on a result that owns no lease"
        );
    }

    #[test]
    fn probe_round_trips_as_camel_case() {
        let probe = MediaProbe {
            duration_seconds: 14.0,
            has_audio: true,
            has_video: true,
            audio_duration_seconds: Some(8.761437),
            video_duration_seconds: Some(14.0),
            width: Some(720),
            height: Some(720),
            frame_rate: Some(10.0),
        };
        let json = serde_json::to_value(&probe).unwrap();
        assert_eq!(json["durationSeconds"], 14.0);
        assert_eq!(json["audioDurationSeconds"], 8.761437);
        assert_eq!(json["frameRate"], 10.0);
        assert_eq!(probe, serde_json::from_value(json).unwrap());
    }

    #[test]
    fn audio_extraction_round_trips() {
        let extraction = AudioExtraction {
            source: MediaSource {
                file_name: "audio-001.wav".to_owned(),
                byte_len: 280_444,
                sha256: "ab".repeat(32),
            },
            duration_seconds: 8.72,
            model: ModelIdentity {
                name: "ggml-base.en.bin".to_owned(),
                sha256: "cd".repeat(32),
                language: "en".to_owned(),
            },
            segments: vec![TranscriptSegment {
                start_seconds: 0.0,
                end_seconds: 8.72,
                text: "hello".to_owned(),
            }],
            text: "hello".to_owned(),
        };
        let json = serde_json::to_value(&extraction).unwrap();
        assert_eq!(json["model"]["language"], "en");
        assert_eq!(json["segments"][0]["startSeconds"], 0.0);
        assert_eq!(extraction, serde_json::from_value(json).unwrap());
    }
}
