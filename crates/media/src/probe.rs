//! Container inspection via `ffprobe`.
//!
//! Probing is cheap and runs before any decode, so duration limits reject an
//! oversized input before a single sample is converted.

use std::path::Path;

use serde::Deserialize;

use crate::cancel::CancellationToken;
use crate::config::MediaBounds;
use crate::error::MediaError;
use crate::proc::run_tool;
use crate::types::{MediaProbe, ProbeDecision};

const PROGRAM: &str = "ffprobe";

/// Raw `ffprobe` JSON, restricted to the fields the engine reads.
#[derive(Debug, Deserialize)]
struct Ffprobe {
    #[serde(default)]
    format: Option<FfFormat>,
    #[serde(default)]
    streams: Vec<FfStream>,
}

#[derive(Debug, Deserialize)]
struct FfFormat {
    #[serde(default)]
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfStream {
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    avg_frame_rate: Option<String>,
}

fn parse_fps(raw: &str) -> Option<f64> {
    let (num, den) = raw.split_once('/')?;
    let num: f64 = num.parse().ok()?;
    let den: f64 = den.parse().ok()?;
    if den.abs() < f64::EPSILON {
        return None;
    }
    let fps = num / den;
    fps.is_finite().then_some(fps)
}

fn parse_duration(raw: &str) -> Option<f64> {
    let value: f64 = raw.parse().ok()?;
    value.is_finite().then_some(value)
}

/// Build a [`MediaProbe`] from `ffprobe` JSON.
pub(crate) fn parse_probe(json: &str) -> Result<MediaProbe, MediaError> {
    let raw: Ffprobe = serde_json::from_str(json).map_err(|e| MediaError::InvalidOutput {
        program: PROGRAM.to_owned(),
        reason: format!("JSON did not match the expected probe shape: {e}"),
    })?;

    let container_duration = raw
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .and_then(parse_duration);

    let mut duration_seconds = container_duration.unwrap_or(0.0);
    let mut audio_duration_seconds = None;
    let mut video_duration_seconds = None;
    let mut width = None;
    let mut height = None;
    let mut frame_rate = None;
    let mut has_audio = false;
    let mut has_video = false;

    for stream in &raw.streams {
        match stream.codec_type.as_deref() {
            Some("audio") => {
                has_audio = true;
                if let Some(d) = stream.duration.as_deref().and_then(parse_duration) {
                    audio_duration_seconds = Some(d);
                    duration_seconds = duration_seconds.max(d);
                }
            }
            Some("video") => {
                has_video = true;
                width = stream.width;
                height = stream.height;
                frame_rate = stream.avg_frame_rate.as_deref().and_then(parse_fps);
                if let Some(d) = stream.duration.as_deref().and_then(parse_duration) {
                    video_duration_seconds = Some(d);
                    duration_seconds = duration_seconds.max(d);
                }
            }
            _ => {}
        }
    }

    if !has_audio && !has_video {
        return Err(MediaError::InvalidOutput {
            program: PROGRAM.to_owned(),
            reason: "the container has neither an audio nor a video stream".to_owned(),
        });
    }

    Ok(MediaProbe {
        duration_seconds,
        has_audio,
        has_video,
        audio_duration_seconds,
        video_duration_seconds,
        width,
        height,
        frame_rate,
    })
}

/// Arguments for a metadata-only probe.
pub(crate) fn probe_args(input: &Path) -> Vec<String> {
    vec![
        "-v".to_owned(),
        "error".to_owned(),
        "-print_format".to_owned(),
        "json".to_owned(),
        "-show_format".to_owned(),
        "-show_streams".to_owned(),
        input.as_os_str().to_string_lossy().into_owned(),
    ]
}

/// Decide which stages to run, and reject an over-long input first.
pub(crate) fn plan(
    probe: &MediaProbe,
    bounds: &MediaBounds,
    interval_seconds: f64,
) -> Result<ProbeDecision, MediaError> {
    if probe.duration_seconds > bounds.max_duration_seconds {
        return Err(MediaError::LimitExceeded {
            limit: "input duration".to_owned(),
            observed: format!("{:.3}s", probe.duration_seconds),
            bound: format!("{:.3}s", bounds.max_duration_seconds),
        });
    }

    let decision = ProbeDecision {
        want_audio: probe.has_audio,
        want_video: probe.has_video,
    };

    // Frame count is bounded before any decode so an interval that would produce
    // too many frames is rejected up front.
    if decision.want_video {
        let planned =
            planned_frame_times(probe.duration_seconds, interval_seconds, probe.frame_rate);
        if planned.len() > bounds.max_frames {
            return Err(MediaError::LimitExceeded {
                limit: "planned frame count".to_owned(),
                observed: planned.len().to_string(),
                bound: bounds.max_frames.to_string(),
            });
        }
    }

    Ok(decision)
}

/// Read container metadata for `input`.
pub(crate) fn probe(
    input: &Path,
    bounds: &MediaBounds,
    budget_ms: u64,
    cancel: &CancellationToken,
    private_paths: &[&Path],
) -> Result<MediaProbe, MediaError> {
    cancel.checkpoint()?;
    let output = run_tool(
        PROGRAM,
        &probe_args(input),
        bounds,
        budget_ms,
        cancel,
        private_paths,
    )?;
    parse_probe(output.stdout_text(PROGRAM)?)
}

/// Frame presentation times, snapped down to the frame grid.
///
/// Sampling at whole seconds can land between frames. Snapping to
/// `floor(t * fps) / fps` makes the reported timestamp an actual presentation
/// time rather than a seek request that merely approximates one.
pub(crate) fn planned_frame_times(
    duration_seconds: f64,
    interval_seconds: f64,
    frame_rate: Option<f64>,
) -> Vec<f64> {
    let interval = if interval_seconds.is_finite() && interval_seconds > 0.0 {
        interval_seconds
    } else {
        4.0
    };
    if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return Vec::new();
    }

    let mut times = Vec::new();
    let mut index = 0_u32;
    loop {
        let raw = f64::from(index) * interval;
        if raw >= duration_seconds {
            break;
        }
        times.push(snap_to_frame(raw, frame_rate));
        index += 1;
        // Guard against a pathological interval producing an unbounded loop.
        if index > 100_000 {
            break;
        }
    }
    times
}

/// Snap a sample time down to the nearest frame presentation time.
pub(crate) fn snap_to_frame(seconds: f64, frame_rate: Option<f64>) -> f64 {
    match frame_rate {
        Some(fps) if fps.is_finite() && fps > 0.0 => {
            let frame = (seconds * fps).floor();
            let snapped = frame / fps;
            // Guard against float drift pushing the value above the frame grid.
            if snapped <= seconds {
                snapped
            } else {
                seconds
            }
        }
        _ => seconds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL_PROBE: &str = r#"{"streams":[{"index":0,"codec_name":"h264","codec_type":"video","duration":"14.000000","width":720,"height":720,"avg_frame_rate":"10/1"},{"index":1,"codec_name":"aac","codec_type":"audio","duration":"8.761437","sample_rate":"16000","channels":1}],"format":{"duration":"14.000000","format_name":"mov,mp4,m4a,3gp,3g2,mj2","nb_streams":"2"}}"#;

    #[test]
    fn parses_the_real_clip_stream_layout() {
        let probe = parse_probe(REAL_PROBE).unwrap();
        assert_eq!(probe.duration_seconds, 14.0);
        assert!(probe.has_audio && probe.has_video);
        assert_eq!(probe.audio_duration_seconds, Some(8.761437));
        assert_eq!(probe.video_duration_seconds, Some(14.0));
        assert_eq!(probe.width, Some(720));
        assert_eq!(probe.height, Some(720));
        assert_eq!(probe.frame_rate, Some(10.0));
    }

    #[test]
    fn rejects_a_container_with_no_usable_stream() {
        let err = parse_probe(r#"{"streams":[],"format":{"duration":"1.0"}}"#).unwrap_err();
        assert_eq!(err.code(), "media/invalid_output");
    }

    #[test]
    fn rejects_json_that_is_not_a_probe() {
        assert_eq!(
            parse_probe("not json").unwrap_err().code(),
            "media/invalid_output"
        );
        assert_eq!(
            parse_probe("[]").unwrap_err().code(),
            "media/invalid_output"
        );
    }

    #[test]
    fn container_duration_drives_the_ceiling() {
        let bounds = MediaBounds {
            max_duration_seconds: 10.0,
            ..MediaBounds::default()
        };
        let probe = parse_probe(REAL_PROBE).unwrap();
        let err = plan(&probe, &bounds, 4.0).unwrap_err();
        assert_eq!(err.code(), "media/limit_exceeded");
        assert!(format!("{err}").contains("14.000s"));
    }

    #[test]
    fn frame_plan_is_bounded_before_decode() {
        let bounds = MediaBounds {
            max_frames: 3,
            ..MediaBounds::default()
        };
        let probe = parse_probe(REAL_PROBE).unwrap();
        assert_eq!(
            plan(&probe, &bounds, 4.0).unwrap_err().code(),
            "media/limit_exceeded"
        );
    }

    #[test]
    fn audio_only_sources_skip_frame_work() {
        let probe = MediaProbe {
            duration_seconds: 8.0,
            has_audio: true,
            has_video: false,
            audio_duration_seconds: Some(8.0),
            video_duration_seconds: None,
            width: None,
            height: None,
            frame_rate: None,
        };
        let decision = plan(&probe, &MediaBounds::default(), 4.0).unwrap();
        assert!(decision.want_audio);
        assert!(!decision.want_video);
    }

    #[test]
    fn sample_times_snap_to_the_frame_grid() {
        // 10 fps: 4.3s is frame 43 (4.3s), 4.37s snaps down to 4.3s.
        assert!((snap_to_frame(4.37, Some(10.0)) - 4.3).abs() < 1e-9);
        // 29.97 fps: 1.0s is not on the frame grid, so it snaps down to frame 29.
        assert!((snap_to_frame(1.0, Some(29.97)) - 29.0 / 29.97).abs() < 1e-9);
        // A time already on the grid is left alone.
        let on_grid = 30.0 / 29.97;
        assert!((snap_to_frame(on_grid, Some(29.97)) - on_grid).abs() < 1e-9);
        // No frame rate: pass through unchanged.
        assert_eq!(snap_to_frame(1.234, None), 1.234);
    }

    #[test]
    fn frame_times_are_ascending_and_inside_the_duration() {
        let times = planned_frame_times(14.0, 4.0, Some(10.0));
        assert_eq!(times, vec![0.0, 4.0, 8.0, 12.0]);
        assert!(times.windows(2).all(|w| w[0] < w[1]));
        assert!(times.iter().all(|t| *t >= 0.0 && *t < 14.0));
    }

    #[test]
    fn degenerate_inputs_produce_no_frame_times() {
        assert!(planned_frame_times(0.0, 4.0, Some(10.0)).is_empty());
        assert!(planned_frame_times(-1.0, 4.0, Some(10.0)).is_empty());
        assert!(planned_frame_times(f64::NAN, 4.0, Some(10.0)).is_empty());
        // A nonsensical interval must not loop forever or produce NaN.
        let times = planned_frame_times(14.0, 0.0, Some(10.0));
        assert!(times.iter().all(|t| t.is_finite()));
    }

    #[test]
    fn probe_args_never_invoke_a_shell() {
        let args = probe_args(Path::new("/tmp/a b;rm -rf x.wav"));
        assert_eq!(args.last().unwrap(), "/tmp/a b;rm -rf x.wav");
        assert!(args.iter().any(|a| a == "-print_format"));
    }

    #[test]
    fn fps_parsing_handles_divergent_and_broken_rates() {
        assert_eq!(parse_fps("10/1"), Some(10.0));
        assert_eq!(parse_fps("30000/1001"), Some(30000.0 / 1001.0));
        assert_eq!(parse_fps("0/0"), None);
        assert_eq!(parse_fps("N/A"), None);
        assert_eq!(parse_fps("30"), None);
    }
}
