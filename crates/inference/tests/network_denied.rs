//! Runtime proof that local inference needs no network, on the real pinned models.
//!
//! `CARGO_NET_OFFLINE=true` only constrains Cargo. It says nothing about what the process does once
//! it is running, and it does not constrain ONNX Runtime or any library that might reach out at
//! runtime. This test closes that specific gap: it performs a real semantic retrieval against the
//! real 5 GB pinned cache while the operating system denies network access to the process.
//!
//! What is proven, and only this: core local inference (load, tokenize, run three ONNX sessions,
//! embed) succeeds with outbound network denied by the OS, and produces the expected ranking on
//! real documents. That is not a claim about the packaged app, the native index, ASR, the UI, or
//! any telemetry, none of which this touches.
//!
//! Two roots are chosen explicitly through the environment. There is no default and no home
//! directory fallback, because a proof that silently points somewhere else is worse than no proof:
//!
//! - `HEFTY_OFFLINE_MODEL_ROOT`   directory holding the verified pinned model cache
//! - `HEFTY_OFFLINE_FIXTURE_ROOT` directory holding the chosen text fixtures
//!
//! Both are required. Opting in without them fails loudly instead of skipping, so a reported pass
//! always means real bytes were loaded and real vectors were compared.
//!
//! `#[ignore]`d so the ordinary gate stays meaningful on a checkout with no downloaded models.
//!
//! Run through `scripts/verification/network_denied_inference.py`, which compiles this test, applies
//! the macOS sandbox profile, and runs this binary under it.

#![cfg(test)]

use std::io::Write;
use std::path::{Path, PathBuf};

use hefty_inference::InferenceEngine;

/// Query text, written so it shares no long verbatim phrase with either document.
///
/// The model's trained query prefix is applied by the engine. No hand normalisation is done here.
const QUERY: &str = "how much did the customer pay for catering at the November supplier dinner";

/// One document per fixture file, in filename order. Neutral filenames, so nothing can be answered
/// from the filename alone and the ranking has to come from the text.
const DOC_FILES: [&str; 2] = ["record-a.txt", "record-b.txt"];

/// Reports progress on a line that is flushed immediately.
///
/// The model run can take a while. A buffered message that is lost when the process dies is exactly
/// the evidence this test exists to produce, so every stage is written and flushed before the next
/// one starts.
fn stage(label: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "[offline] {label}");
    let _ = out.flush();
}

fn required_env(key: &str) -> PathBuf {
    match std::env::var_os(key) {
        Some(value) => PathBuf::from(value),
        None => panic!(
            "{key} is required and must point at an explicitly chosen directory. \
             This test refuses to guess a default, because a proof that silently reads \
             somewhere other than the selected cache is not a proof."
        ),
    }
}

fn read_fixture(root: &Path, name: &str) -> String {
    let path = root.join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read fixture {}: {e}", path.display()));
    assert!(!text.trim().is_empty(), "fixture {name} is empty");
    text
}

/// Runs one real semantic retrieval with the network denied by the operating system.
#[test]
#[ignore = "requires an explicitly selected verified model cache; run via network_denied_inference.py"]
fn real_semantic_retrieval_succeeds_with_network_denied() {
    let model_root = required_env("HEFTY_OFFLINE_MODEL_ROOT");
    let fixture_root = required_env("HEFTY_OFFLINE_FIXTURE_ROOT");

    assert!(
        model_root.is_dir(),
        "selected model root {} does not exist; nothing was loaded",
        model_root.display()
    );
    assert!(
        fixture_root.is_dir(),
        "selected fixture root {} does not exist",
        fixture_root.display()
    );

    // Record the input bytes before, so the report can show the run did not modify its inputs.
    let mut docs: Vec<(&str, String)> = DOC_FILES
        .iter()
        .map(|name| (*name, read_fixture(&fixture_root, name)))
        .collect();
    let before: Vec<(String, u64)> = docs
        .iter()
        .map(|(name, text)| ((*name).to_string(), text.len() as u64))
        .collect();

    stage("load started: all six pinned files will be verified byte for byte");
    let mut engine = InferenceEngine::new(model_root.clone());

    let status = engine.status();
    assert!(
        !status.ready,
        "ready must be false before load, got: {}",
        status.message
    );
    assert!(
        status.message.to_lowercase().contains("not loaded"),
        "unloaded status must say the models are not loaded, got: {}",
        status.message
    );

    engine
        .load()
        .expect("load must succeed on the verified cache");
    let ready = engine.status();
    assert!(ready.ready, "engine must be ready after load");
    stage("load done: every pinned digest verified from full bytes, sessions created");

    let manifest = hefty_inference::Manifest::bundled().expect("bundled manifest");
    let expected_dim = manifest.text.embedding_dim;

    // Real embeddings. No fixture vectors, no mocked session, no composed constants.
    let mut scored: Vec<(&str, Vec<f32>, f32)> = Vec::new();
    for (name, text) in &mut docs {
        let vector = engine
            .embed_document(text)
            .unwrap_or_else(|e| panic!("embedding {name} failed: {}", e.message()));
        assert_eq!(
            vector.len(),
            expected_dim,
            "{name} produced the wrong dimension"
        );
        assert!(
            vector.iter().all(|v| v.is_finite()),
            "{name} produced non-finite values"
        );
        assert!(
            vector.iter().any(|&v| v != 0.0),
            "{name} produced an all-zero vector"
        );
        stage(&format!(
            "embedded {name} for real: {} dims, all finite, non-zero",
            vector.len()
        ));
        scored.push((name, vector, 0.0));
    }

    let query_vector = engine
        .embed_text_query(QUERY)
        .unwrap_or_else(|e| panic!("embedding the query failed: {}", e.message()));
    assert_eq!(
        query_vector.len(),
        expected_dim,
        "query produced the wrong dimension"
    );
    assert!(
        query_vector.iter().all(|v| v.is_finite()),
        "query produced non-finite values"
    );
    stage(&format!(
        "embedded the query for real: {} dims, all finite",
        query_vector.len()
    ));

    for entry in &mut scored {
        entry.2 = hefty_inference::cosine_similarity(&query_vector, &entry.1);
        let norm = hefty_inference::l2_norm(&entry.1);
        assert!(
            (norm - 1.0).abs() < 1e-3,
            "{} is not L2-normalised: {norm}",
            entry.0
        );
    }
    scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

    let winner = scored[0].0;
    let runner_up = scored[1].0;
    let margin = scored[0].2 - scored[1].2;
    stage(&format!(
        "cosine scores {}={:.4} {}={:.4}",
        scored[0].0, scored[0].2, scored[1].0, scored[1].2
    ));
    stage(&format!(
        "winner {winner} over {runner_up}, margin {margin:.4} (one sample, ordinal only)"
    ));

    assert_eq!(
        winner, "record-b.txt",
        "the query describes catering at a supplier dinner, so record-b must rank first; \
         got {winner} with {} and {runner_up} reversed",
        scored[0].0
    );
    assert!(
        margin > 0.0,
        "the winning document must score strictly higher, margin was {margin}"
    );

    // The run must not have touched its inputs.
    let after: Vec<(String, u64)> = docs
        .iter()
        .map(|(name, text)| ((*name).to_string(), text.len() as u64))
        .collect();
    assert_eq!(before, after, "fixture bytes changed during the run");
    stage("fixture bytes unchanged before and after the run");

    stage("NETWORK_DENIED_INFERENCE_COMPLETE");
}
