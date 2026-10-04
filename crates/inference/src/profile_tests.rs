//! Load-stage attribution for the real 5 GB pinned cache.
//!
//! One `#[ignore]` test, deliberately one process per sample, because the question is how a single
//! `load()` invocation spends wall time. Everything is measured against one shared clock inside one
//! process; nothing is inferred by subtracting two separate runs.
//!
//! Run:
//! ```text
//! cargo test --release --lib profile_full_cache_load_stages -- --ignored --nocapture --test-threads=1
//! ```
//!
//! The cache root defaults to the repository's own `models/` directory, which is read-only input.
//! Point `HEFTY_LOAD_PROFILE_ROOT` elsewhere to profile a different verified cache.
//!
//! What it prints, and what it deliberately does not print: stage names, wall times, vector
//! dimensions, and normalised-vector checks. No file paths, no query text, no embedding values, and
//! no digest-skipping shortcuts. `verify_all` runs in full on every sample; that is the integrity
//! contract being measured, not bypassed.

#![cfg(test)]

use std::path::PathBuf;
use std::time::Instant;

use crate::profile;
use crate::InferenceEngine;

/// Finite document text, fixed here so every sample embeds byte-identical input.
const DOC: &str =
    "Quarterly revenue rose to 41.2 million dollars, driven by enterprise subscriptions \
in the northern region and a twelve percent reduction in infrastructure cost per request.";

/// Finite visual-space query, fixed so every sample is comparable.
const PLANET_QUERY: &str = "a photograph of the ringed planet saturn against a black star field";

/// Pinned Arctic tokenizer digest, checked in this test so the sample cannot silently run against a
/// substituted file.
const ARCTIC_TOKENIZER_SHA: &str =
    "91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854";

fn cache_root() -> PathBuf {
    match std::env::var_os("HEFTY_LOAD_PROFILE_ROOT") {
        Some(value) => PathBuf::from(value),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models"),
    }
}

/// Smallest meaningful stage check, run before the expensive one.
///
/// Validates the production `Manifest::verify_spec_files` seam, using the same code path `load` uses
/// for the whole cache. If this fails, the expensive sample would be measuring the wrong thing, so it
/// runs first and separately.
///
/// **Scope correction.** This verifies the *entire* text spec, not just the 711,649-byte tokenizer.
/// `verify_spec_files` walks every pinned file of the spec, which for `text` includes the 416 MiB
/// `model.onnx`, so it needs a real downloaded cache. The name and an earlier draft of this comment
/// both implied a single small file; that was wrong, and it is why this test could not pass on a
/// fresh checkout. The tokenizer digest is asserted separately below, after the spec verifies.
///
/// `#[ignore]`d for that reason: a test that cannot pass without a multi-hundred-megabyte cache does
/// not belong in the ordinary gate, and an early `return` would report a pass while proving nothing.
/// Opting in against a missing cache still **fails** with `ModelsMissing` rather than skipping, so a
/// run that reports success always means real bytes were verified.
#[test]
#[ignore = "requires selected verified public model cache; opt in explicitly"]
fn profile_one_pinned_tokenizer_through_the_production_verify_seam() {
    let root = cache_root();
    let manifest = crate::Manifest::bundled().expect("bundled manifest");
    let file = manifest
        .text
        .files
        .iter()
        .find(|f| f.path == "tokenizer.json")
        .expect("the pinned arctic tokenizer");

    let started = Instant::now();
    // Production seam: the same `verify_file` call chain `load` uses, not a shell `shasum`.
    crate::Manifest::verify_spec_files(&root, &manifest.text)
        .expect("the whole text spec, including the pinned tokenizer, must verify");
    let took = started.elapsed();

    assert_eq!(
        file.sha256, ARCTIC_TOKENIZER_SHA,
        "pinned digest in the manifest changed"
    );
    assert!(file.bytes > 0, "the pinned tokenizer declares no size");
    // Report both numbers, because "text spec" and "tokenizer" are different scopes and conflating
    // them is what made this test look smaller than it is.
    let spec_bytes: u64 = manifest.text.files.iter().map(|f| f.bytes).sum();
    println!(
        "[probe] production verify_spec_files verified the WHOLE text spec ({} files, {} bytes) \
         in {:.3}ms; pinned arctic tokenizer is {} of those bytes",
        manifest.text.files.len(),
        spec_bytes,
        took.as_secs_f64() * 1000.0,
        file.bytes
    );
}

/// Per-file digest cost, plus the throughput that follows from it.
///
/// This is the attribution the stage list cannot give: `verify_all` is one stage covering six
/// files, and the question is whether the cost is one big file or proportional to bytes. Runs the
/// same `sha256_file` production path, reads the cache only, and is bounded by the cache size
/// (~5 GB of reads, no session construction), so it is far cheaper than a full load sample.
#[test]
#[ignore = "reads the whole 5 GB cache to attribute digest cost per file"]
fn profile_digest_cost_per_file() {
    let root = cache_root();
    let manifest = profile::stage("manifest_bundled", || {
        crate::Manifest::bundled().expect("bundled manifest")
    });
    let mut total_bytes = 0u64;
    let mut total_time = std::time::Duration::ZERO;
    for spec in [&manifest.visual, &manifest.text] {
        for file in &spec.files {
            let path = root.join(&spec.directory).join(&file.path);
            let started = Instant::now();
            let digest = crate::hash::sha256_file(&path).expect("digest a pinned file");
            let took = started.elapsed();
            assert_eq!(digest, file.sha256, "digest mismatch on a pinned file");
            total_bytes += file.bytes;
            total_time += took;
            let mbps = if took.as_secs_f64() > 0.0 {
                file.bytes as f64 / took.as_secs_f64() / 1_000_000.0
            } else {
                f64::INFINITY
            };
            println!(
                "[digest] {:<20} {:>12} bytes in {:>10.3}ms = {:>8.1} MB/s",
                file.path,
                file.bytes,
                took.as_secs_f64() * 1000.0,
                mbps
            );
        }
    }
    let overall = total_bytes as f64 / total_time.as_secs_f64() / 1_000_000.0;
    println!(
        "[digest] TOTAL {:>12} bytes in {:>10.3}ms = {:.1} MB/s (single-threaded)",
        total_bytes,
        total_time.as_secs_f64() * 1000.0,
        overall
    );
    // Sanity bound on the claim: if this were I/O bound on a cold cache the per-file rate would be
    // wildly uneven. Reporting the ratio, not just the total, keeps the two explanations apart.
    println!("[digest] PROFILE_COMPLETE");
}

/// The expensive sample: one whole-cache `load`, one document embed, one visual-query embed, and a
/// timed engine drop, all in one accounted process.
///
/// Bounded by the test harness default timeout; run it with an explicit wall bound when using it as
/// a gate.
#[test]
#[ignore = "expensive: profiles the real 5 GB pinned cache, one sample per process"]
fn profile_full_cache_load_stages() {
    let root = cache_root();
    // The observer origin is fixed at first use, which is this line. Everything the report shows is
    // measured from here, so process startup before this point is genuinely outside the account and
    // is reported as such by the caller's own wall clock rather than silently absorbed.
    let _ = profile::origin_elapsed();
    profile::reset();
    println!("[run] stage observer armed");

    let manifest = profile::stage("manifest_bundled", || {
        crate::Manifest::bundled().expect("bundled manifest")
    });
    println!("[run] pinned total bytes = {}", manifest.total_bytes());

    // `new` is constructed but `status()` is deliberately NOT called before `load`: `status()`
    // walks the whole cache with `verify_all`, so calling it here would hash 5 GB a second time and
    // leave an unmeasured gap in front of the stage this run exists to attribute. The ready
    // contract is asserted below from the state `load` actually sets.
    let mut engine = profile::stage("engine_new", || InferenceEngine::new(root.clone()));
    println!("[run] engine constructed without touching the cache");

    profile::try_stage("load_total", || engine.load())
        .expect("load must succeed on a verified cache");

    let ready = engine.status();
    assert!(
        ready.ready,
        "engine must report ready after a successful load"
    );
    println!("[run] after load: ready={}", ready.ready);

    let doc = profile::try_stage("embed_document", || engine.embed_document(DOC))
        .expect("document embedding must succeed");
    assert_eq!(
        doc.len(),
        manifest.text.embedding_dim,
        "document embedding dim"
    );
    assert!(
        doc.iter().all(|v| v.is_finite()),
        "document embedding has non-finite values"
    );
    assert!(
        doc.iter().any(|&v| v != 0.0),
        "document embedding is all zeros"
    );
    let doc_norm = crate::l2_norm(&doc);
    assert!(
        (doc_norm - 1.0).abs() < 1e-3,
        "document embedding is not L2-normalised: {doc_norm}"
    );

    let visual = profile::try_stage("embed_visual_query", || {
        engine.embed_visual_query(PLANET_QUERY)
    })
    .expect("visual query embedding must succeed");
    assert_eq!(
        visual.len(),
        manifest.visual.embedding_dim,
        "visual query embedding dim"
    );
    assert!(
        visual.iter().all(|v| v.is_finite()),
        "visual query embedding has non-finite values"
    );
    assert!(
        visual.iter().any(|&v| v != 0.0),
        "visual query embedding is all zeros"
    );
    let visual_norm = crate::l2_norm(&visual);
    assert!(
        (visual_norm - 1.0).abs() < 1e-3,
        "visual query embedding is not L2-normalised: {visual_norm}"
    );
    println!(
        "[run] embeddings verified: doc {}d norm {:.6}, visual {}d norm {:.6}",
        doc.len(),
        doc_norm,
        visual.len(),
        visual_norm
    );

    profile::report("[run]");
    println!("[run] dropping engine now");

    // Drop is timed separately because releasing three ONNX sessions and two tokenizers is real
    // teardown work, and a desktop app pays it. A failure here still logs.
    profile::stage("engine_drop", || drop(engine));
    profile::report("[run] post-drop");

    // Final line so a truncated log is distinguishable from a completed one.
    println!("[run] PROFILE_COMPLETE");
}

/// Do-nothing control.
///
/// The point of a control: it establishes what this harness costs when it does no model work, so a
/// later number can be read against a floor instead of against zero. Without it, any reported cost
/// looks like cost attributable to whatever was being measured.
#[test]
#[ignore = "control: measures harness overhead with no model work"]
fn profile_do_nothing_control() {
    let _ = profile::origin_elapsed();
    profile::reset();
    let manifest = profile::stage("manifest_bundled", || {
        crate::Manifest::bundled().expect("bundled manifest")
    });
    let engine = profile::stage("engine_new", || InferenceEngine::new(cache_root()));
    // `status()` walks the whole cache with verify_all. That is real work, so it is staged rather
    // than left in an unmeasured gap.
    let ready_status = profile::stage("status_after_new", || engine.status());
    println!("[control] after new: ready={}", ready_status.ready);
    profile::stage("drop_without_load", || drop(engine));
    println!("[control] pinned total bytes = {}", manifest.total_bytes());
    profile::report("[control]");
    println!("[control] PROFILE_COMPLETE");
}
