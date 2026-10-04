//! Downloads every pinned model file with digest verification.
//!
//! ```text
//! cargo run --manifest-path crates/inference/Cargo.toml --example prepare_models -- models
//! ```
//!
//! Prints one line per progress tick and a final summary. Exits non-zero on any failure so it can be
//! used in CI or a setup script.

use std::path::PathBuf;
use std::process::ExitCode;

use hefty_inference::{prepare_models, InferenceEngine};

fn main() -> ExitCode {
    let root = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("models"), PathBuf::from);

    println!("hefty-inference prepare_models");
    println!("model root: {}", root.display());

    let engine = InferenceEngine::new(root.clone());
    println!("before: {}", engine.status().message);

    let mut last_percent = -1.0f32;
    let result = prepare_models(&root, |progress| {
        let percent = progress.fraction() * 100.0;
        // Keep the log readable: one line per whole percent.
        if (percent - last_percent).abs() >= 1.0 || percent >= 100.0 {
            last_percent = percent;
            println!(
                "[{percent:6.2}%] {:>12} / {:>12}  {}",
                progress.downloaded_bytes, progress.total_bytes, progress.message
            );
        }
    });

    match result {
        Ok(()) => {
            println!(
                "after: {}",
                InferenceEngine::new(root.clone()).status().message
            );
            println!("all pinned model files present and digest-verified");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "prepare_models failed [{}]: {}",
                error.code().as_str(),
                error.message()
            );
            ExitCode::FAILURE
        }
    }
}
