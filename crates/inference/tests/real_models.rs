//! Real inference against the real pinned models.
//!
//! Skipped, loudly, when the model root is absent. Never fakes a vector.
//!
//! ```text
//! HEFTY_INFERENCE_MODELS=models cargo test --manifest-path crates/inference/Cargo.toml --test real_models -- --nocapture
//! ```
//!
//! The model root defaults to `models` at the repository root.

use std::path::PathBuf;

use hefty_inference::{
    cosine_similarity, l2_norm, ErrorCode, InferenceEngine, Manifest, ModelSpec,
};

/// Model root. `HEFTY_INFERENCE_MODELS` wins; otherwise walk up from the crate directory to find the
/// repository `models/` directory, because cargo runs integration tests with the crate as cwd.
fn model_root() -> PathBuf {
    if let Ok(explicit) = std::env::var("HEFTY_INFERENCE_MODELS") {
        return PathBuf::from(explicit);
    }
    let marker = "siglip2-so400m-patch16-256/vision_model.onnx";
    let mut dir = std::env::current_dir().expect("current dir");
    for _ in 0..6 {
        let candidate = dir.join("models");
        if candidate.join(marker).is_file() {
            return candidate;
        }
        if !dir.pop() {
            break;
        }
    }
    PathBuf::from("models")
}

/// Repository root, resolved by walking up until both `models/` and `crates/` exist, so scratch
/// files land in the repository's ignored `.local/` rather than inside the crate.
fn repo_root() -> PathBuf {
    let mut dir = std::env::current_dir().expect("current dir");
    for _ in 0..6 {
        if dir.join("models").is_dir() && dir.join("crates").is_dir() {
            return dir;
        }
        if !dir.pop() {
            break;
        }
    }
    std::env::current_dir().expect("current dir")
}

/// A one-file spec pointing at a real pinned file, so a corruption test does not need to copy 416 MB.
fn single_file_spec(base: &ModelSpec, index: usize) -> ModelSpec {
    let mut spec = base.clone();
    spec.files = vec![base.files[index].clone()];
    spec
}

fn fixtures() -> PathBuf {
    repo_root().join(".local/inference/fixtures")
}

/// Returns false and prints why, so a skipped real test is never mistaken for a pass.
fn require_models() -> bool {
    let root = model_root();
    let marker = root.join("siglip2-so400m-patch16-256/vision_model.onnx");
    if marker.is_file() {
        return true;
    }
    eprintln!(
        "SKIPPED real inference test: {} is absent. Run `cargo run --manifest-path crates/inference/Cargo.toml --example prepare_models -- models` first.",
        marker.display()
    );
    false
}

fn fixture_image() -> PathBuf {
    fixtures().join("fixture_pattern.png")
}

fn write_fixture_image() -> PathBuf {
    let path = fixture_image();
    if path.is_file() {
        return path;
    }
    std::fs::create_dir_all(fixtures()).expect("create fixtures dir");
    let size = 256u32;
    let mut image = image::RgbImage::new(size, size);
    let cell = size / 8;
    for y in 0..size {
        for x in 0..size {
            let cx = x / cell;
            let cy = y / cell;
            let base = match (cx % 4, cy % 4) {
                (0, _) => (220, 40, 40),
                (1, _) => (40, 200, 60),
                (_, 0) => (40, 90, 220),
                (_, 1) => (230, 210, 40),
                _ => (30, 30, 30),
            };
            let pixel = if (x + y) % 64 < 8 {
                image::Rgb([250, 250, 250])
            } else {
                image::Rgb(base.into())
            };
            image.put_pixel(x, y, pixel);
        }
    }
    image.save(&path).expect("write fixture image");
    path
}

fn loaded_engine() -> InferenceEngine {
    let mut engine = InferenceEngine::new(model_root());
    engine.load().expect("load real models");
    engine
}

#[test]
fn real_visual_space_separates_matching_from_unrelated_query() {
    if !require_models() {
        return;
    }
    let image = write_fixture_image();
    let mut engine = loaded_engine();

    let embedded = engine.embed_image(&image).expect("embed image");
    let matching = engine
        .embed_visual_query("a generated test pattern of coloured squares")
        .expect("embed matching query");
    let unrelated = engine
        .embed_visual_query("an aerial photograph of a snowy mountain range")
        .expect("embed unrelated query");

    let manifest = Manifest::bundled().expect("bundled manifest");
    assert_eq!(embedded.len(), manifest.visual.embedding_dim);
    assert_eq!(matching.len(), manifest.visual.embedding_dim);
    assert!(
        (l2_norm(&embedded) - 1.0).abs() < 1e-4,
        "image vector not normalised"
    );
    assert!(
        embedded.iter().all(|v| v.is_finite()),
        "non-finite image embedding"
    );

    let sim_match = cosine_similarity(&embedded, &matching);
    let sim_unrelated = cosine_similarity(&embedded, &unrelated);
    assert!(
        sim_match > sim_unrelated,
        "visual space did not separate: {sim_match} <= {sim_unrelated}"
    );
    println!(
        "visual: dim={} cosine(matching)={sim_match:.4} cosine(unrelated)={sim_unrelated:.4}",
        embedded.len()
    );
}

#[test]
fn real_text_space_separates_matching_from_unrelated_query() {
    if !require_models() {
        return;
    }
    let mut engine = loaded_engine();
    let manifest = Manifest::bundled().expect("bundled manifest");

    let document = engine
        .embed_document("Invoice 2026-0142, four adjustable desk lamps, total amount due 154.70 EUR, net 30 days.")
        .expect("embed document");
    let matching = engine
        .embed_text_query("total amount due")
        .expect("embed query");
    let unrelated = engine
        .embed_text_query("photograph of a bicycle leaning on a brick wall")
        .expect("embed unrelated query");

    assert_eq!(document.len(), manifest.text.embedding_dim);
    assert!(
        (l2_norm(&document) - 1.0).abs() < 1e-4,
        "document vector not normalised"
    );
    assert!(
        (l2_norm(&matching) - 1.0).abs() < 1e-4,
        "query vector not normalised"
    );

    let sim_match = cosine_similarity(&document, &matching);
    let sim_unrelated = cosine_similarity(&document, &unrelated);
    assert!(
        sim_match > sim_unrelated,
        "text space did not separate: {sim_match} <= {sim_unrelated}"
    );
    println!(
        "text: dim={} cosine(matching)={sim_match:.4} cosine(unrelated)={sim_unrelated:.4}",
        document.len()
    );
}

#[test]
fn real_query_prefix_changes_the_text_embedding() {
    if !require_models() {
        return;
    }
    // Proves the prefix is applied to queries and not silently dropped or applied to documents.
    let mut engine = loaded_engine();
    let manifest = Manifest::bundled().expect("bundled manifest");
    let text = "quarterly revenue report";

    let document = engine.embed_document(text).expect("embed document");
    let query = engine.embed_text_query(text).expect("embed query");
    let sim = cosine_similarity(&document, &query);
    assert!(
        (sim - 1.0).abs() > 1e-3,
        "query prefix had no measurable effect (cosine {sim}); the prefix may not be applied"
    );
    assert!(!manifest.text.query_prefix.is_empty());
    println!("prefix effect: cosine(document, prefixed query) = {sim:.4}");
}

#[test]
fn real_cached_files_verify_by_digest_on_every_load() {
    if !require_models() {
        return;
    }
    // The 5 GB of genuinely downloaded files must verify against the pins, repeatedly.
    let manifest = Manifest::bundled().expect("bundled manifest");
    let root = model_root();
    for _ in 0..2 {
        Manifest::verify_spec_files(&root, &manifest.visual).expect("visual files must verify");
        Manifest::verify_spec_files(&root, &manifest.text).expect("text files must verify");
    }
    let mut engine = InferenceEngine::new(root);
    engine.load().expect("load over verified cache");
    engine.load().expect("second load re-verifies");
}

#[test]
fn real_corrupted_cached_file_is_a_checksum_mismatch_not_a_load() {
    if !require_models() {
        return;
    }
    // Take a real pinned file, corrupt one byte, and prove the digest check catches it.
    // Uses the real upstream tokenizer so the pinned digest is a real published value.
    let manifest = Manifest::bundled().expect("bundled manifest");
    let spec = single_file_spec(&manifest.text, 1);
    assert_eq!(spec.files[0].path, "tokenizer.json");
    let source = Manifest::file_path(&model_root(), &spec, &spec.files[0]);
    let scratch_root = repo_root().join(".local/inference/corrupt-test/models");
    let scratch = Manifest::file_path(&scratch_root, &spec, &spec.files[0]);
    let _ = std::fs::remove_dir_all(scratch_root.parent().expect("scratch parent"));
    std::fs::create_dir_all(scratch.parent().expect("scratch parent")).expect("create scratch dir");

    let pristine = std::fs::read(&source).expect("read real tokenizer");
    // Pristine bytes verify: proves the digest logic, not just its failure branch.
    std::fs::write(&scratch, &pristine).expect("write clean tokenizer");
    Manifest::verify_spec_files(&scratch_root, &spec).expect("clean copy must verify");

    // Flip one byte and it must fail.
    let mut corrupt = pristine.clone();
    let last = corrupt.len() - 1;
    corrupt[last] = corrupt[last].wrapping_add(1);
    std::fs::write(&scratch, &corrupt).expect("write corrupt tokenizer");
    let error = Manifest::verify_spec_files(&scratch_root, &spec)
        .expect_err("the corrupt tokenizer must not verify");
    assert_eq!(error.code(), ErrorCode::ChecksumMismatch);
    assert!(
        error.message().contains("checksum"),
        "message is not actionable: {}",
        error.message()
    );
    println!("corruption detected: {}", error.message());

    // Truncation is caught too: same size class, shorter content.
    std::fs::write(&scratch, &pristine[..pristine.len() / 2]).expect("write truncated tokenizer");
    let error = Manifest::verify_spec_files(&scratch_root, &spec)
        .expect_err("a truncated tokenizer must not verify");
    assert_eq!(error.code(), ErrorCode::ChecksumMismatch);

    // A full load over a root that has the corrupt file must refuse, not partially succeed.
    let mut engine = InferenceEngine::new(scratch_root.clone());
    let error = engine
        .load()
        .expect_err("a root with a corrupt file must not load");
    assert!(
        matches!(
            error.code(),
            ErrorCode::ChecksumMismatch | ErrorCode::ModelsMissing
        ),
        "unexpected code {}",
        error.code().as_str()
    );
    assert!(!engine.status().ready);
    assert!(
        engine.status().message.contains("prepare_models"),
        "status message is not actionable: {}",
        engine.status().message
    );

    // No embedding may succeed against that root.
    let error = engine
        .embed_document("anything")
        .expect_err("an unloaded, corrupt root must not embed");
    assert_eq!(error.code(), ErrorCode::NotLoaded);
}

#[test]
fn real_missing_models_produce_an_actionable_typed_error() {
    let empty = repo_root().join(".local/inference/does-not-exist/models");
    let mut engine = InferenceEngine::new(empty.clone());
    let status = engine.status();
    assert!(!status.ready);
    assert!(
        status.message.contains("prepare_models"),
        "{}",
        status.message
    );

    let error = engine.load().expect_err("missing models must not load");
    assert_eq!(error.code(), ErrorCode::ModelsMissing);

    // Embedding before load is typed, not a panic and not a silent zero vector.
    let error = engine
        .embed_document("anything")
        .expect_err("must not embed unloaded");
    assert_eq!(error.code(), ErrorCode::NotLoaded);
}

#[test]
fn real_load_is_idempotent_and_reuses_sessions() {
    if !require_models() {
        return;
    }
    let mut engine = loaded_engine();
    engine.load().expect("second load");
    let a = engine.embed_document("same text").expect("embed a");
    let b = engine.embed_document("same text").expect("embed b");
    assert_eq!(a, b, "repeated inference must be deterministic");
}
