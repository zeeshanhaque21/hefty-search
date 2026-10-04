//! Visual match check: prove a sampled frame matches its documented scene.
//!
//! This drives the real [`hefty_inference::InferenceEngine`] over frames produced
//! by [`hefty_media`], using the existing public SigLIP2 models. It exists to
//! record a timed visual match for the media fixture: the planet query must score
//! higher against the 2 s frame than against the geometric frame at 8 s.
//!
//! ```text
//! cargo run --release --manifest-path crates/media/Cargo.toml --example verify_frames -- \
//!     --models <model-root> --frames <frame-dir>
//! ```
//!
//! Prints one line per comparison with the measured similarity. Exits non-zero if
//! the expected frame does not win.

use std::path::PathBuf;
use std::process::ExitCode;

use hefty_inference::{cosine_similarity, l2_norm, InferenceEngine};
use hefty_media::{CancellationToken, FrameFormat, MediaEngine, MediaEngineConfig};

/// Query for the fixture's 0-6 s scene, from the fixture manifest.
const PLANET_QUERY: &str = "a blue planet viewed from space with swirling white clouds";

/// Query for the fixture's 6-14 s scene, from the fixture manifest.
const GEOMETRIC_QUERY: &str = "a blue square on a white background";

struct Options {
    models: PathBuf,
    scratch: PathBuf,
    frames: PathBuf,
    media: PathBuf,
    model: PathBuf,
    interval: f64,
}

fn parse_args() -> Result<Options, String> {
    let mut models = None;
    let mut scratch = None;
    let mut frames = None;
    let mut media = None;
    let mut model = None;
    let mut interval = 2.0_f64;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--models" => models = Some(PathBuf::from(args.next().ok_or("--models needs a path")?)),
            "--scratch" => {
                scratch = Some(PathBuf::from(args.next().ok_or("--scratch needs a path")?))
            }
            "--frames" => frames = Some(PathBuf::from(args.next().ok_or("--frames needs a path")?)),
            "--media" => media = Some(PathBuf::from(args.next().ok_or("--media needs a path")?)),
            "--model" => model = Some(PathBuf::from(args.next().ok_or("--model needs a path")?)),
            "--frame-seconds" => {
                interval = args
                    .next()
                    .ok_or("--frame-seconds needs a value")?
                    .parse()
                    .map_err(|_| "bad number")?
            }
            other => return Err(format!("unknown option {other}")),
        }
    }

    Ok(Options {
        models: models.ok_or("--models is required")?,
        scratch: scratch.unwrap_or_else(|| std::env::temp_dir().join("hefty-media-verify")),
        frames: frames.ok_or("--frames is required")?,
        media: media.ok_or("--media is required")?,
        model: model.ok_or("--model is required")?,
        interval,
    })
}

fn run() -> Result<(), String> {
    let options = parse_args();

    // The options are resolved first so a usage error never starts a decode.
    let options = options?;
    let _ = std::fs::remove_dir_all(&options.frames);
    std::fs::create_dir_all(&options.frames).map_err(|e| format!("create frame dir: {e}"))?;

    let config = MediaEngineConfig::new(&options.scratch, &options.model)
        .with_frame_sampling(options.interval, FrameFormat::Jpeg)
        .with_frame_output_dir(&options.frames);
    let extraction = MediaEngine::new(config)
        .extract_video(&options.media, &CancellationToken::new())
        .map_err(|e| e.to_string())?;

    println!("frames sampled:");
    for frame in &extraction.frames {
        println!(
            "  #{:03} t={:6.2}s {} bytes",
            frame.index, frame.timestamp_seconds, frame.byte_len
        );
    }

    // One model load, reused for every comparison.
    let mut engine = InferenceEngine::new(options.models.clone());
    engine.load().map_err(|e| e.to_string())?;

    let planet_vector = engine
        .embed_visual_query(PLANET_QUERY)
        .map_err(|e| e.to_string())?;
    let geometric_vector = engine
        .embed_visual_query(GEOMETRIC_QUERY)
        .map_err(|e| e.to_string())?;
    println!(
        "query norms: planet={:.4} geometric={:.4}",
        l2_norm(&planet_vector),
        l2_norm(&geometric_vector)
    );

    let mut frames = Vec::new();
    for frame in &extraction.frames {
        let vector = engine.embed_image(&frame.path).map_err(|e| e.to_string())?;
        let planet = cosine_similarity(&vector, &planet_vector);
        let geometric = cosine_similarity(&vector, &geometric_vector);
        frames.push((frame.timestamp_seconds, planet, geometric));
        println!(
            "MEASURED t={:6.2}s planet_sim={planet:.4} geometric_sim={geometric:.4} winner={}",
            frame.timestamp_seconds,
            if planet > geometric {
                "planet"
            } else {
                "geometric"
            }
        );
    }

    // The fixture's 2 s frame is the NASA scene and 8 s is the geometric one.
    let at_2s = frames
        .iter()
        .find(|(t, _, _)| (*t - 2.0).abs() < 0.05)
        .ok_or("no frame sampled at 2 s")?;
    let at_8s = frames
        .iter()
        .find(|(t, _, _)| (*t - 8.0).abs() < 0.05)
        .ok_or("no frame sampled at 8 s")?;

    println!(
        "\nRESULT: 2s planet={:.4} vs 8s planet={:.4}",
        at_2s.1, at_8s.1
    );
    println!(
        "RESULT: 2s geometric={:.4} vs 8s geometric={:.4}",
        at_2s.2, at_8s.2
    );

    if at_2s.1 <= at_8s.1 {
        return Err("the planet query did not score the 2 s frame above the 8 s frame".to_owned());
    }
    if at_2s.2 >= at_8s.2 {
        return Err(
            "the geometric query did not score the 8 s frame above the 2 s frame".to_owned(),
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("verify_frames failed: {message}");
            ExitCode::FAILURE
        }
    }
}
