//! Bounded audio decoding to the PCM format the recognizer expects.
//!
//! `whisper-cli` accepts only flac, mp3, ogg and wav. Converting to 16 kHz mono
//! s16le PCM in one bounded pass covers every source the engine supports and
//! gives an exact, measurable size for the decoded payload before the recognizer
//! is allowed to allocate for it.

use std::path::Path;

use crate::cancel::CancellationToken;
use crate::config::MediaBounds;
use crate::error::MediaError;
use crate::proc::{run_tool, ToolArgs};

const PROGRAM: &str = "ffmpeg";

/// Recognizer sample rate in hertz.
pub(crate) const SAMPLE_RATE: u32 = 16_000;

/// Recognizer channel count. Mono only.
pub(crate) const CHANNELS: u32 = 1;

/// Bytes per second of decoded PCM: 16 000 samples/s * 2 bytes * 1 channel.
pub(crate) const BYTES_PER_SECOND: u64 = SAMPLE_RATE as u64 * 2 * CHANNELS as u64;

/// Arguments that decode any input to 16 kHz mono s16le WAV.
pub(crate) fn decode_args(input: &Path, output: &Path) -> ToolArgs {
    vec![
        "-nostdin".to_owned(),
        "-v".to_owned(),
        "error".to_owned(),
        "-y".to_owned(),
        "-i".to_owned(),
        input.as_os_str().to_string_lossy().into_owned(),
        // Drop any video; audio only.
        "-vn".to_owned(),
        "-ac".to_owned(),
        CHANNELS.to_string(),
        "-ar".to_owned(),
        SAMPLE_RATE.to_string(),
        "-c:a".to_owned(),
        "pcm_s16le".to_owned(),
        "-f".to_owned(),
        "wav".to_owned(),
        output.as_os_str().to_string_lossy().into_owned(),
    ]
}

/// Decode `input` to bounded 16 kHz mono PCM at `output`.
///
/// Returns the decoded size in bytes.
pub(crate) fn decode_speech_pcm(
    input: &Path,
    output: &Path,
    bounds: &MediaBounds,
    budget_ms: u64,
    cancel: &CancellationToken,
    private_paths: &[&Path],
) -> Result<u64, MediaError> {
    cancel.checkpoint()?;
    run_tool(
        PROGRAM,
        &decode_args(input, output),
        bounds,
        budget_ms,
        cancel,
        private_paths,
    )?;

    let byte_len = std::fs::metadata(output)
        .map_err(|e| MediaError::io("stat decoded audio", output, e))?
        .len();
    if byte_len <= 44 {
        return Err(MediaError::InvalidOutput {
            program: PROGRAM.to_owned(),
            reason: "decoded audio contained no samples".to_owned(),
        });
    }
    if byte_len > bounds.max_decoded_audio_bytes {
        return Err(MediaError::LimitExceeded {
            limit: "decoded audio size".to_owned(),
            observed: byte_len.to_string(),
            bound: bounds.max_decoded_audio_bytes.to_string(),
        });
    }
    Ok(byte_len)
}

/// Decoded duration in seconds, derived from the PCM byte count.
///
/// A WAV header is present, so the sample payload is slightly under this. The
/// value is a duration bound, never a reported transcript position.
pub(crate) fn duration_from_pcm(byte_len: u64) -> f64 {
    byte_len as f64 / BYTES_PER_SECOND as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_args_pin_rate_channels_and_pcm_codec() {
        let args = decode_args(Path::new("/in/clip.mp4"), Path::new("/out/a.wav"));
        assert!(args.windows(2).any(|w| w == ["-ar", "16000"]));
        assert!(args.windows(2).any(|w| w == ["-ac", "1"]));
        assert!(args.windows(2).any(|w| w == ["-c:a", "pcm_s16le"]));
        assert!(args.contains(&"-vn".to_owned()), "video must be dropped");
        assert!(args.contains(&"-nostdin".to_owned()));
        assert_eq!(args.last().unwrap(), "/out/a.wav");
    }

    #[test]
    fn decode_args_pass_paths_without_a_shell() {
        let args = decode_args(Path::new("/in/a;rm -rf b.mp4"), Path::new("/out/a.wav"));
        assert!(args.contains(&"/in/a;rm -rf b.mp4".to_owned()));
    }

    #[test]
    fn bytes_per_second_matches_the_documented_rate() {
        assert_eq!(BYTES_PER_SECOND, 32_000);
        // 14 seconds of mono 16 kHz s16 PCM.
        assert!((duration_from_pcm(14 * BYTES_PER_SECOND) - 14.0).abs() < 1e-9);
    }
}
