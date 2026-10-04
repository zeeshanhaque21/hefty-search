//! Latency profile for one real media file, by STAGE.
//!
//! The earlier audio run reported 762.75s wall clock for an 8.7 second fixture,
//! which is far more than speech recognition should cost. This measures where
//! that time actually goes instead of guessing. Static stage names only: no
//! transcript text, no file paths, and no personal content is printed.
//!
//! Lexical-only (empty model root) and models-loaded runs are compared on the
//! SAME fixture so the inference contribution is isolated. Two samples per
//! variant at most; this is a diagnostic, not a benchmark.

use hefty_search::inference_bridge::InferenceBridge;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".local")
        .join("media-fixture")
        .join("audio-001.wav")
}

fn asr_model() -> PathBuf {
    if let Some(p) = std::env::var_os("HEFTY_ASR_MODEL") {
        return PathBuf::from(p);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".local")
        .join("media-extraction")
        .join("models")
        .join("ggml-base.en.bin")
}

#[test]
fn audio_stage_profile_isolates_asr_from_embedding() {
    let model = asr_model();
    assert!(
        model.exists(),
        "the pinned speech model is missing at {}",
        model.display()
    );
    let src = fixture();
    assert!(src.exists(), "missing fixture: {}", src.display());

    let scratch = tempfile::tempdir().unwrap();
    // Empty model root: the inference engine can never be ready, so no embedding
    // is attempted. This isolates the media engine cost by itself.
    let empty_models = scratch.path().join("no-models");
    std::fs::create_dir_all(&empty_models).unwrap();

    let bridge =
        hefty_search::media::MediaBridge::new(&empty_models, &scratch.path().join("scratch"));
    let inference = InferenceBridge::new(empty_models);
    assert!(
        !inference.status().ready,
        "an empty model root must leave inference not ready"
    );

    let never = || false;

    // Two samples. The first is a cold run, the second is warm, so a one-off
    // cost (page cache, first process spawn) is visible rather than averaged away.
    for sample in 1..=2u32 {
        let t0 = Instant::now();
        let out = bridge
            .index_audio(&src, &inference, &never)
            .expect("audio extraction must succeed");
        let elapsed = t0.elapsed();
        println!(
            "PROFILE sample={sample} variant=asr_only_no_models stage=media_total_ms={} occurrences={}",
            elapsed.as_millis(),
            out.occurrences.len()
        );
    }
}

/// The comparison run: the SAME fixture with the real 5 GB model root, timing
/// the inference stages separately from the media stage.
///
/// This is the variant that reproduces the original 762.75s run, so it isolates
/// exactly which stage owns that time.
#[test]
fn audio_stage_profile_with_real_models_separates_inference_cost() {
    let model_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("models");
    if !model_root.join("snowflake-arctic-embed-m-v1.5").exists() {
        panic!(
            "the real models are absent at {}; this comparison must not silently skip",
            model_root.display()
        );
    }
    let src = fixture();
    let scratch = tempfile::tempdir().unwrap();

    let t_new = Instant::now();
    let inference = InferenceBridge::new(model_root.clone());
    let new_ms = t_new.elapsed().as_millis();
    let ready_after_new = inference.status().ready;
    println!("PROFILE stage=inference_new_ms={new_ms} ready_after_new={ready_after_new}");

    let t_load = Instant::now();
    inference
        .load()
        .expect("the real models must load for this comparison");
    let load_ms = t_load.elapsed().as_millis();
    println!(
        "PROFILE stage=inference_load_ms={load_ms} ready={}",
        inference.status().ready
    );

    // One short-text embedding, which is what the media bridge actually does per
    // transcript span.
    let t_embed = Instant::now();
    let v = inference
        .embed_document("blue office chair")
        .expect("embedding must succeed");
    let embed_ms = t_embed.elapsed().as_millis();
    println!(
        "PROFILE stage=embed_document_ms={embed_ms} dim={} ready={}",
        v.as_ref().map(|x| x.len()).unwrap_or(0),
        inference.status().ready
    );

    let bridge =
        hefty_search::media::MediaBridge::new(&model_root, &scratch.path().join("scratch"));
    let never = || false;
    let t_media = Instant::now();
    let out = bridge
        .index_audio(&src, &inference, &never)
        .expect("audio extraction must succeed");
    println!(
        "PROFILE variant=models_loaded stage=media_total_ms={} occurrences={}",
        t_media.elapsed().as_millis(),
        out.occurrences.len()
    );
}
