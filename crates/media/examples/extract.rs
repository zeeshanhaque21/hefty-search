//! Provider-runnable media extraction over a real file.
//!
//! This is the crate's runnable deliverable: it extracts a transcript and, for
//! video, sampled frames from a real media file using local tools only. The
//! search backend can call the same [`hefty_media::MediaEngine`] API directly;
//! this binary exists so the pipeline can be exercised without the app.
//!
//! ```text
//! cargo run --release --manifest-path crates/media/Cargo.toml --example extract -- \
//!     --model <ggml-model> <media-path>
//! ```
//!
//! Prints the transcript with time positions and the sampled frames. The input
//! path is echoed because the operator supplied it; nothing else about the
//! filesystem is disclosed.

use std::path::PathBuf;
use std::process::ExitCode;

use hefty_media::{CancellationToken, FrameFormat, MediaEngine, MediaEngineConfig};

/// Usage line for a wrong invocation.
const USAGE: &str =
    "usage: extract --model <ggml-model> [--scratch <dir>] [--frame-seconds <n>] <media-path>";

/// Parsed command line.
struct Options {
    model: PathBuf,
    scratch: PathBuf,
    frame_seconds: f64,
    input: PathBuf,
}

fn parse_args() -> Result<Options, String> {
    let mut model = None;
    let mut scratch = None;
    let mut frame_seconds = 4.0_f64;
    let mut input = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model = Some(PathBuf::from(args.next().ok_or("--model needs a path")?)),
            "--scratch" => {
                scratch = Some(PathBuf::from(args.next().ok_or("--scratch needs a path")?))
            }
            "--frame-seconds" => {
                let raw = args.next().ok_or("--frame-seconds needs a number")?;
                frame_seconds = raw.parse().map_err(|_| "--frame-seconds needs a number")?;
                if !frame_seconds.is_finite() || frame_seconds <= 0.0 {
                    return Err("--frame-seconds must be a positive number".to_owned());
                }
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => {
                if input.is_some() {
                    return Err("exactly one media path is expected".to_owned());
                }
                input = Some(PathBuf::from(other));
            }
        }
    }

    Ok(Options {
        model: model.ok_or("--model is required")?,
        scratch: scratch.unwrap_or_else(|| std::env::temp_dir().join("hefty-media")),
        frame_seconds,
        input: input.ok_or("a media path is required")?,
    })
}

fn run() -> Result<(), String> {
    let options = parse_args()?;
    let config = MediaEngineConfig::new(&options.scratch, &options.model)
        .with_frame_sampling(options.frame_seconds, FrameFormat::Jpeg);
    let engine = MediaEngine::new(config);
    let cancel = CancellationToken::new();

    let probe = engine
        .probe(&options.input, &cancel)
        .map_err(|e| e.to_string())?;
    println!("source: {}", options.input.display());
    println!("duration: {:.3}s", probe.duration_seconds);
    println!(
        "streams: audio={} video={}",
        probe.has_audio, probe.has_video
    );

    if probe.has_audio {
        let audio = engine
            .extract_audio(&options.input, &cancel)
            .map_err(|e| e.to_string())?;
        println!(
            "\ntranscript (model {} sha256 {})",
            audio.model.name, audio.model.sha256
        );
        for segment in &audio.segments {
            println!(
                "  [{:7.2} -> {:7.2}] {}",
                segment.start_seconds, segment.end_seconds, segment.text
            );
        }
        if audio.segments.is_empty() {
            println!("  (no speech recognized)");
        }
    }

    if probe.has_video {
        let video = engine
            .extract_video(&options.input, &cancel)
            .map_err(|e| e.to_string())?;
        println!("\nframes:");
        for frame in &video.frames {
            println!(
                "  #{:03} t={:6.2}s {:>9} bytes  {}",
                frame.index,
                frame.timestamp_seconds,
                frame.byte_len,
                frame.path.display()
            );
        }
    }

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("extract failed: {message}");
            if message.contains("required") {
                eprintln!("{USAGE}");
            }
            ExitCode::FAILURE
        }
    }
}
