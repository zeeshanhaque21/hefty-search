//! Speech recognition through the `whisper-cli` executable.
//!
//! The recognizer is driven directly as a process. Nothing in this module is
//! allowed to invent text: every returned segment comes from bytes the recognizer
//! wrote after decoding real samples.

use std::path::Path;

use serde::Deserialize;

use crate::cancel::CancellationToken;
use crate::config::MediaBounds;
use crate::error::MediaError;
use crate::proc::run_tool;
use crate::types::TranscriptSegment;

const PROGRAM: &str = "whisper-cli";

/// Segment markers the recognizer emits for non-speech audio.
const BLANK_MARKERS: [&str; 2] = ["[BLANK_AUDIO]", "[SILENCE]"];

/// Recognizer JSON, restricted to the fields the engine reads.
#[derive(Debug, Deserialize)]
struct WhisperJson {
    #[serde(default)]
    transcription: Vec<WhisperSegment>,
}

#[derive(Debug, Deserialize)]
struct WhisperSegment {
    #[serde(default)]
    offsets: Option<Offsets>,
    #[serde(default)]
    text: String,
}

/// Recognizer segment offsets. The units are milliseconds.
#[derive(Debug, Deserialize)]
struct Offsets {
    #[serde(default)]
    from: Option<i64>,
    #[serde(default)]
    to: Option<i64>,
}

/// A segment carrying a usable position and real recognized text.
fn is_meaningful(segment: &WhisperSegment) -> bool {
    let text = segment.text.trim();
    if text.is_empty() {
        return false;
    }
    !BLANK_MARKERS
        .iter()
        .any(|marker| text.eq_ignore_ascii_case(marker))
}

/// Parse recognizer JSON into positioned segments in milliseconds-as-seconds.
///
/// `offsets` is authoritative and expressed in milliseconds. The `timestamps`
/// string is deliberately not parsed: a wall-clock string would reintroduce the
/// hour/minute ambiguity this avoids by construction.
pub(crate) fn parse_segments(
    json: &str,
    bounds: &MediaBounds,
) -> Result<Vec<TranscriptSegment>, MediaError> {
    let raw: WhisperJson = serde_json::from_str(json).map_err(|e| MediaError::InvalidOutput {
        program: PROGRAM.to_owned(),
        reason: format!("JSON did not match the expected transcript shape: {e}"),
    })?;

    if raw.transcription.len() > bounds.max_segments {
        return Err(MediaError::LimitExceeded {
            limit: "transcript segment count".to_owned(),
            observed: raw.transcription.len().to_string(),
            bound: bounds.max_segments.to_string(),
        });
    }

    let mut segments = Vec::with_capacity(raw.transcription.len());
    let mut bytes = 0_usize;

    for segment in &raw.transcription {
        let Some(offsets) = segment.offsets.as_ref() else {
            return Err(MediaError::InvalidOutput {
                program: PROGRAM.to_owned(),
                reason: "a segment carried no offsets, so its position is unknown".to_owned(),
            });
        };
        let (Some(from_ms), Some(to_ms)) = (offsets.from, offsets.to) else {
            return Err(MediaError::InvalidOutput {
                program: PROGRAM.to_owned(),
                reason: "a segment carried incomplete offsets".to_owned(),
            });
        };
        if to_ms < from_ms {
            return Err(MediaError::InvalidOutput {
                program: PROGRAM.to_owned(),
                reason: "a segment ended before it started".to_owned(),
            });
        }

        // `offsets` are milliseconds; cast through f64 rather than `From<i64>`,
        // which f64 does not implement.
        let start_seconds = from_ms as f64 / 1000.0;
        let end_seconds = to_ms as f64 / 1000.0;
        if !start_seconds.is_finite() || !end_seconds.is_finite() {
            return Err(MediaError::InvalidOutput {
                program: PROGRAM.to_owned(),
                reason: "a segment carried a non-finite timestamp".to_owned(),
            });
        }

        if !is_meaningful(segment) {
            continue;
        }

        bytes += segment.text.len();
        if bytes > bounds.max_transcript_bytes {
            return Err(MediaError::LimitExceeded {
                limit: "transcript size".to_owned(),
                observed: bytes.to_string(),
                bound: bounds.max_transcript_bytes.to_string(),
            });
        }

        segments.push(TranscriptSegment {
            start_seconds,
            end_seconds,
            text: segment.text.trim().to_owned(),
        });
    }

    Ok(segments)
}

/// Join segments in time order with single spaces.
pub(crate) fn join_text(segments: &[TranscriptSegment]) -> String {
    segments
        .iter()
        .map(|s| s.text.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Recognizer arguments for a decoded PCM file.
#[allow(clippy::too_many_arguments)]
pub(crate) fn asr_args(
    model: &Path,
    pcm: &Path,
    json_prefix: &Path,
    language: &str,
    threads: u32,
    best_of: u32,
) -> Vec<String> {
    vec![
        "-m".to_owned(),
        model.as_os_str().to_string_lossy().into_owned(),
        "-f".to_owned(),
        pcm.as_os_str().to_string_lossy().into_owned(),
        "-l".to_owned(),
        language.to_owned(),
        "-t".to_owned(),
        threads.to_string(),
        "-bo".to_owned(),
        best_of.to_string(),
        "-oj".to_owned(),
        "-of".to_owned(),
        json_prefix.as_os_str().to_string_lossy().into_owned(),
        "-np".to_owned(),
    ]
}

/// Run the recognizer over a decoded PCM file and return positioned segments.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transcribe(
    model: &Path,
    pcm: &Path,
    json_prefix: &Path,
    language: &str,
    threads: u32,
    best_of: u32,
    bounds: &MediaBounds,
    budget_ms: u64,
    cancel: &CancellationToken,
    private_paths: &[&Path],
) -> Result<Vec<TranscriptSegment>, MediaError> {
    cancel.checkpoint()?;
    let args = asr_args(model, pcm, json_prefix, language, threads, best_of);
    run_tool(PROGRAM, &args, bounds, budget_ms, cancel, private_paths)?;

    let json_path = json_prefix.with_extension("json");
    let json = std::fs::read_to_string(&json_path)
        .map_err(|e| MediaError::io("read transcript from", &json_path, e))?;
    parse_segments(&json, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shape captured from a real `whisper-cli -oj` run over the fixture audio.
    const REAL_TRANSCRIPT: &str = r#"{"systeminfo":"AVX = 1 | AVX2 = 1 |","model":{"type":"base","multilingual":false,"params":74066305,"n_vocab":51864},"params":{"model":"models/ggml-base.en.bin","language":"en","translate":false},"result":{"language":"en"},"transcription":[{"timestamps":{"from":"00:00:00,000","to":"00:00:08,720"},"offsets":{"from":0,"to":8720},"text":" Invoice Arctic 4821. The total is $246.80. The delivery contains a blue office chair."}]}"#;

    #[test]
    fn parses_a_real_segment_with_millisecond_offsets() {
        let segments = parse_segments(REAL_TRANSCRIPT, &MediaBounds::default()).unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].start_seconds, 0.0);
        assert!((segments[0].end_seconds - 8.72).abs() < 1e-9);
        assert!(segments[0].text.contains("blue office chair"));
    }

    #[test]
    fn offsets_are_read_as_milliseconds_not_clock_strings() {
        // 7250 ms must be 7.25 s, not read as a malformed HH:MM:SS value.
        let json = r#"{"transcription":[{"offsets":{"from":7000,"to":7250},"text":"ok"}]}"#;
        let segments = parse_segments(json, &MediaBounds::default()).unwrap();
        assert!((segments[0].start_seconds - 7.0).abs() < 1e-9);
        assert!((segments[0].end_seconds - 7.25).abs() < 1e-9);
    }

    #[test]
    fn segment_text_is_trimmed() {
        let json = r#"{"transcription":[{"offsets":{"from":0,"to":100},"text":"  padded  "}]}"#;
        let segments = parse_segments(json, &MediaBounds::default()).unwrap();
        assert_eq!(segments[0].text, "padded");
    }

    #[test]
    fn blank_audio_and_silence_segments_are_dropped() {
        let json = r#"{"transcription":[
            {"offsets":{"from":0,"to":100},"text":"[BLANK_AUDIO]"},
            {"offsets":{"from":100,"to":200},"text":"[SILENCE]"},
            {"offsets":{"from":200,"to":300},"text":"   "},
            {"offsets":{"from":300,"to":400},"text":"real words"}
        ]}"#;
        let segments = parse_segments(json, &MediaBounds::default()).unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].text, "real words");
    }

    #[test]
    fn empty_transcription_is_valid_and_not_an_error() {
        let segments = parse_segments(r#"{"transcription":[]}"#, &MediaBounds::default()).unwrap();
        assert!(segments.is_empty());
    }

    #[test]
    fn a_segment_without_offsets_is_rejected_rather_than_guessed() {
        let json = r#"{"transcription":[{"text":"unpositioned words"}]}"#;
        let err = parse_segments(json, &MediaBounds::default()).unwrap_err();
        assert_eq!(err.code(), "media/invalid_output");
        assert!(format!("{err}").contains("offsets"));
    }

    #[test]
    fn incomplete_offsets_are_rejected() {
        let json = r#"{"transcription":[{"offsets":{"from":0},"text":"x"}]}"#;
        assert_eq!(
            parse_segments(json, &MediaBounds::default())
                .unwrap_err()
                .code(),
            "media/invalid_output"
        );
    }

    #[test]
    fn a_reversed_segment_is_rejected() {
        let json = r#"{"transcription":[{"offsets":{"from":900,"to":100},"text":"x"}]}"#;
        assert_eq!(
            parse_segments(json, &MediaBounds::default())
                .unwrap_err()
                .code(),
            "media/invalid_output"
        );
    }

    #[test]
    fn segment_count_bound_is_enforced() {
        let bounds = MediaBounds {
            max_segments: 1,
            ..MediaBounds::default()
        };
        let json = r#"{"transcription":[
            {"offsets":{"from":0,"to":100},"text":"a"},
            {"offsets":{"from":100,"to":200},"text":"b"}
        ]}"#;
        let err = parse_segments(json, &bounds).unwrap_err();
        assert_eq!(err.code(), "media/limit_exceeded");
    }

    #[test]
    fn transcript_size_bound_is_enforced() {
        let bounds = MediaBounds {
            max_transcript_bytes: 4,
            ..MediaBounds::default()
        };
        let json =
            r#"{"transcription":[{"offsets":{"from":0,"to":100},"text":"far too many bytes"}]}"#;
        assert_eq!(
            parse_segments(json, &bounds).unwrap_err().code(),
            "media/limit_exceeded"
        );
    }

    #[test]
    fn malformed_json_is_an_invalid_output_not_a_panic() {
        assert_eq!(
            parse_segments("{{{", &MediaBounds::default())
                .unwrap_err()
                .code(),
            "media/invalid_output"
        );
    }

    #[test]
    fn joined_text_preserves_time_order() {
        let segments = vec![
            TranscriptSegment {
                start_seconds: 0.0,
                end_seconds: 1.0,
                text: "first".to_owned(),
            },
            TranscriptSegment {
                start_seconds: 1.0,
                end_seconds: 2.0,
                text: " second ".to_owned(),
            },
        ];
        assert_eq!(join_text(&segments), "first second");
    }

    #[test]
    fn asr_args_pass_paths_without_a_shell() {
        let args = asr_args(
            Path::new("/m/ggml-base.en.bin"),
            Path::new("/t/a.wav"),
            Path::new("/t/out"),
            "en",
            4,
            5,
        );
        assert!(args.windows(2).any(|w| w == ["-m", "/m/ggml-base.en.bin"]));
        assert!(args.windows(2).any(|w| w == ["-of", "/t/out"]));
        assert!(args.iter().any(|a| a == "-oj"));
        assert!(args.iter().any(|a| a == "-np"));
        assert!(args.iter().any(|a| a == "-t"));
    }
}
