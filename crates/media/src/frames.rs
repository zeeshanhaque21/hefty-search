//! Bounded frame sampling from a video source.
//!
//! One frame is decoded per sample interval. Each sample time is snapped to the
//! frame grid beforehand, so the reported timestamp is a presentation time the
//! source really has rather than an approximation of a seek request.

use std::path::{Path, PathBuf};

use crate::cancel::CancellationToken;
use crate::config::{FrameFormat, MediaBounds};
use crate::error::MediaError;
use crate::probe::planned_frame_times;
use crate::proc::run_tool;
use crate::proc::ToolArgs;
use crate::types::VideoFrame;

const PROGRAM: &str = "ffmpeg";

/// Argument vector handed to `ffmpeg`. Always passed as a vector, never a
/// shell string, so media filenames cannot be reinterpreted as syntax.
/// Arguments for extracting a single frame at `timestamp_seconds`.
fn frame_args(
    input: &Path,
    output: &Path,
    timestamp_seconds: f64,
    format: FrameFormat,
) -> ToolArgs {
    let mut args: ToolArgs = Vec::with_capacity(12);
    // `-nostdin` stops the tool from consuming the caller's stdin.
    args.push("-nostdin".to_owned());
    args.push("-v".to_owned());
    args.push("error".to_owned());
    args.push("-y".to_owned());
    // Input-side seek: decodes only what the sample needs.
    args.push("-ss".to_owned());
    args.push(format!("{timestamp_seconds:.6}"));
    args.push("-i".to_owned());
    args.push(input.as_os_str().to_string_lossy().into_owned());
    args.push("-frames:v".to_owned());
    args.push("1".to_owned());
    args.extend(format.quality_args());
    args.push("-f".to_owned());
    args.push("image2".to_owned());
    args.push(output.as_os_str().to_string_lossy().into_owned());
    args
}

/// Frame file name for a sample index.
pub(crate) fn frame_file_name(index: u32, format: FrameFormat) -> String {
    format!("frame-{index:04}.{}", format.extension())
}

/// Everything one frame-sampling run needs.
pub(crate) struct FrameRequest<'a> {
    /// Video source to sample.
    pub input: &'a Path,
    /// Run scratch directory that receives the frames.
    pub scratch: &'a Path,
    /// Container duration to sample across.
    pub duration_seconds: f64,
    /// Video frame rate, when known, used to snap sample times.
    pub frame_rate: Option<f64>,
    /// Seconds between samples.
    pub interval_seconds: f64,
    /// Encoding for the frames.
    pub format: FrameFormat,
    /// Paths that must not appear in an error message.
    pub private_paths: &'a [&'a Path],
}

/// Sample frames from a video, returning them in time order.
///
/// The planned frame count is bounded before the first decode, so an interval
/// that would produce too many frames is refused without extracting any.
pub(crate) fn extract_frames(
    request: &FrameRequest<'_>,
    bounds: &MediaBounds,
    budget_ms: u64,
    cancel: &CancellationToken,
) -> Result<Vec<VideoFrame>, MediaError> {
    let times = planned_frame_times(
        request.duration_seconds,
        request.interval_seconds,
        request.frame_rate,
    );
    if times.len() > bounds.max_frames {
        return Err(MediaError::LimitExceeded {
            limit: "planned frame count".to_owned(),
            observed: times.len().to_string(),
            bound: bounds.max_frames.to_string(),
        });
    }

    let mut frames = Vec::with_capacity(times.len());
    for (index, timestamp_seconds) in times.into_iter().enumerate() {
        cancel.checkpoint()?;

        let file_name = frame_file_name(index as u32, request.format);
        let output = request.scratch.join(&file_name);
        let args = frame_args(request.input, &output, timestamp_seconds, request.format);
        run_tool(
            PROGRAM,
            &args,
            bounds,
            budget_ms,
            cancel,
            request.private_paths,
        )?;

        let byte_len = std::fs::metadata(&output)
            .map_err(|e| MediaError::io("stat frame", &output, e))?
            .len();
        if byte_len == 0 {
            return Err(MediaError::InvalidOutput {
                program: PROGRAM.to_owned(),
                reason: format!("frame {file_name} decoded to zero bytes"),
            });
        }
        if byte_len > bounds.max_frame_bytes {
            return Err(MediaError::LimitExceeded {
                limit: "frame size".to_owned(),
                observed: byte_len.to_string(),
                bound: bounds.max_frame_bytes.to_string(),
            });
        }

        frames.push(VideoFrame {
            index: index as u32,
            timestamp_seconds,
            file_name,
            byte_len,
            path: output,
        });
    }

    Ok(frames)
}

/// Absolute path a frame will occupy inside `scratch`.
#[allow(dead_code)]
pub(crate) fn frame_path(scratch: &Path, index: u32, format: FrameFormat) -> PathBuf {
    scratch.join(frame_file_name(index, format))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_names_are_zero_padded_and_stable() {
        assert_eq!(frame_file_name(0, FrameFormat::Jpeg), "frame-0000.jpg");
        assert_eq!(frame_file_name(7, FrameFormat::Png), "frame-0007.png");
    }

    #[test]
    fn frame_args_seek_before_decoding_and_emit_one_frame() {
        let args = frame_args(
            Path::new("/in/clip.mp4"),
            Path::new("/out/frame-0000.jpg"),
            2.0,
            FrameFormat::Jpeg,
        );
        // Input-side seek is what makes bounded sampling cheap.
        let ss = args.iter().position(|a| a == "-ss").unwrap();
        let input = args.iter().position(|a| a == "-i").unwrap();
        assert!(ss < input, "seek must precede the input to be fast");
        assert_eq!(args[ss + 1], "2.000000");
        assert_eq!(args[args.len() - 1], "/out/frame-0000.jpg");
        assert_eq!(
            args[args.iter().position(|a| a == "-frames:v").unwrap() + 1],
            "1"
        );
        assert!(args.contains(&"-nostdin".to_owned()));
    }

    #[test]
    fn frame_args_do_not_run_through_a_shell() {
        let args = frame_args(
            Path::new("/in/a;rm -rf b.mp4"),
            Path::new("/out/f.jpg"),
            1.0,
            FrameFormat::Jpeg,
        );
        assert!(args.contains(&"/in/a;rm -rf b.mp4".to_owned()));
    }

    #[test]
    fn png_requests_do_not_pass_a_jpeg_quality_flag() {
        let args = frame_args(
            Path::new("/i.mp4"),
            Path::new("/o.png"),
            0.0,
            FrameFormat::Png,
        );
        assert!(!args.iter().any(|a| a == "-q:v"));
    }

    #[test]
    fn frame_path_matches_the_name_helper() {
        let path = frame_path(Path::new("/scratch"), 3, FrameFormat::Jpeg);
        assert_eq!(path, PathBuf::from("/scratch/frame-0003.jpg"));
    }
}
