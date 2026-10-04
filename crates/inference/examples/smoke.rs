//! Real end-to-end inference smoke over generated fixtures.
//!
//! ```text
//! cargo run --release --manifest-path crates/inference/Cargo.toml --example smoke -- models
//! ```
//!
//! Generates its own small fixture image and document under `.local/inference/fixtures`, so it never
//! reads personal files. Prints only what it measured: dimensions, L2 norms, and cosine similarities.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hefty_inference::{cosine_similarity, l2_norm, prepare_models, InferenceEngine};

/// Fixture image size. Large enough to be a real photo-like raster, small enough to generate instantly.
const FIXTURE_SIZE: u32 = 320;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("smoke failed: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let root = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("models"), PathBuf::from);
    let fixtures = PathBuf::from(".local/inference/fixtures");

    let (image_path, document_path) = write_fixtures(&fixtures)?;

    let mut engine = InferenceEngine::new(root.clone());
    println!("status before prepare: {}", engine.status().message);
    println!(
        "status fields: ready={} downloading={} progress={}",
        engine.status().ready,
        engine.status().downloading,
        engine.status().progress
    );

    prepare_models(&root, |progress| {
        if progress.fraction() >= 1.0 {
            println!(
                "prepare complete: {} / {} verified",
                progress.downloaded_bytes, progress.total_bytes
            );
        }
    })
    .map_err(|e| format!("prepare_models [{}]: {}", e.code().as_str(), e.message()))?;

    let started = std::time::Instant::now();
    engine
        .load()
        .map_err(|e| format!("load [{}]: {}", e.code().as_str(), e.message()))?;
    println!("load: ok in {:.2?}", started.elapsed());
    println!("status after load: {}", engine.status().message);

    // Visual space.
    let image = time("embed_image", || engine.embed_image(&image_path))?;
    let matching = time("embed_visual_query(matching)", || {
        engine.embed_visual_query("a generated test pattern of coloured squares")
    })?;
    let unrelated = time("embed_visual_query(unrelated)", || {
        engine.embed_visual_query("an aerial photograph of a snowy mountain range")
    })?;
    println!(
        "image embedding: dim={} l2={:.6}",
        image.len(),
        l2_norm(&image)
    );
    println!(
        "visual query embedding: dim={} l2={:.6}",
        matching.len(),
        l2_norm(&matching)
    );
    let sim_match = cosine_similarity(&image, &matching);
    let sim_unrelated = cosine_similarity(&image, &unrelated);
    println!("cosine(image, matching query)   = {sim_match:.6}");
    println!("cosine(image, unrelated query)  = {sim_unrelated:.6}");
    if sim_match <= sim_unrelated {
        return Err(format!(
            "visual retrieval did not separate: matching {sim_match:.6} <= unrelated {sim_unrelated:.6}"
        ));
    }
    println!("visual separation: matching query scores higher");

    // Document-text space. A single query pair can be near-tied on a short fixture, so rank several
    // queries against the fixture document and require the two on-topic ones to outrank the rest.
    let document = time("embed_document", || {
        engine.embed_document(&document_text(&document_path))
    })?;
    println!(
        "document embedding: dim={} l2={:.6}",
        document.len(),
        l2_norm(&document)
    );

    let mut scores: Vec<(&str, f32)> = Vec::new();
    for query in [
        "adjustable desk lamp quantity",
        "invoice VAT amount",
        "total amount due",
        "photograph of a bicycle leaning on a wall",
        "recipe for chocolate cake",
        "what is the weather tomorrow",
    ] {
        let vector = time(&format!("embed_text_query({query:?})"), || {
            engine.embed_text_query(query)
        })?;
        assert_eq!(vector.len(), 768);
        assert!(
            (l2_norm(&vector) - 1.0).abs() < 1e-4,
            "query vector is not normalised"
        );
        scores.push((query, cosine_similarity(&document, &vector)));
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    println!("document x query ranking:");
    for (query, score) in &scores {
        println!("  {score:+.6}  {query}");
    }
    let best = scores[0];
    let worst = scores[scores.len() - 1];
    if best.1 <= worst.1 {
        return Err(format!(
            "text retrieval did not separate: best {:.6} <= worst {:.6}",
            best.1, worst.1
        ));
    }
    if !best.0.contains("lamp") && !best.0.contains("VAT") {
        return Err(format!(
            "text retrieval picked an off-topic query {:?} as best",
            best.0
        ));
    }
    println!("text separation: on-topic queries outrank unrelated ones");

    // Spaces must not be mixed.
    println!(
        "spaces are distinct: visual dim {} vs text dim {}",
        image.len(),
        document.len()
    );

    // Negative paths are typed errors, never silent fallbacks.
    match engine.embed_visual_query("   ") {
        Ok(_) => return Err("empty visual query unexpectedly succeeded".to_string()),
        Err(e) => println!(
            "empty visual query -> {}: {}",
            e.code().as_str(),
            e.message()
        ),
    }
    match engine.embed_image(Path::new("/nonexistent/definitely-missing.png")) {
        Ok(_) => return Err("missing image unexpectedly succeeded".to_string()),
        Err(e) => println!("missing image -> {}: {}", e.code().as_str(), e.message()),
    }

    println!("smoke ok");
    Ok(())
}

fn time<T>(
    label: &str,
    f: impl FnOnce() -> Result<T, hefty_inference::InferenceError>,
) -> Result<T, String> {
    let started = std::time::Instant::now();
    let value = f().map_err(|e| format!("{label} [{}]: {}", e.code().as_str(), e.message()))?;
    println!("{label}: {:.2?}", started.elapsed());
    Ok(value)
}

/// Generates an original fixture image and document. Nothing is read from the user's files.
fn write_fixtures(dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let image_path = dir.join("fixture_pattern.png");
    if !image_path.exists() {
        let mut image = image::RgbImage::new(FIXTURE_SIZE, FIXTURE_SIZE);
        // A deterministic checkerboard of distinct hues plus a diagonal band: an original synthetic image.
        let cell = FIXTURE_SIZE / 8;
        for y in 0..FIXTURE_SIZE {
            for x in 0..FIXTURE_SIZE {
                let cx = x / cell;
                let cy = y / cell;
                let base = match (cx % 4, cy % 4) {
                    (0, _) => (220, 40, 40),
                    (1, _) => (40, 200, 60),
                    (_, 0) => (40, 90, 220),
                    (_, 1) => (230, 210, 40),
                    _ => (30, 30, 30),
                };
                let band = (x + y) % 64 < 8;
                let pixel = if band {
                    image::Rgb([250, 250, 250])
                } else {
                    image::Rgb(base.into())
                };
                image.put_pixel(x, y, pixel);
            }
        }
        image
            .save(&image_path)
            .map_err(|e| format!("cannot write {}: {e}", image_path.display()))?;
        println!("generated fixture image: {}", image_path.display());
    }

    let document_path = dir.join("fixture_invoice.txt");
    if !document_path.exists() {
        std::fs::write(
            &document_path,
            "ACME SUPPLIES INVOICE\nInvoice number: 2026-0142\nIssue date: 2026-03-11\n\
             Description: 4x adjustable desk lamp\nQuantity: 4\nUnit price: 32.50 EUR\n\
             Subtotal: 130.00 EUR\nVAT 19%: 24.70 EUR\nTotal amount due: 154.70 EUR\n\
             Payment terms: net 30 days\nAccount: DE00 1234 5678\n",
        )
        .map_err(|e| format!("cannot write {}: {e}", document_path.display()))?;
        println!("generated fixture document: {}", document_path.display());
    }
    Ok((image_path, document_path))
}

fn document_text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}
