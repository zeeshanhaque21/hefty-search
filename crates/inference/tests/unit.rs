//! Offline unit tests. No model download and no inference required.

use std::path::PathBuf;

use hefty_inference::manifest::{Manifest, ModelSpec};
use hefty_inference::{ErrorCode, InferenceError, ModelProgress, ModelStatus};

fn temp_root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hefty-inference-tests-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn bundled_manifest_is_pinned_and_valid() {
    let manifest = Manifest::bundled().expect("bundled manifest must be valid");
    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.visual.embedding_dim, 1152);
    assert_eq!(manifest.text.embedding_dim, 768);
    assert_eq!(manifest.visual.max_sequence_length, 64);
    assert_eq!(manifest.text.max_sequence_length, 512);
    assert_eq!(manifest.visual.license, "Apache-2.0");
    assert_eq!(manifest.text.license, "Apache-2.0");

    for spec in [&manifest.visual, &manifest.text] {
        assert!(
            !spec.revision.is_empty(),
            "{} has no pinned revision",
            spec.id
        );
        assert!(!spec.repository.is_empty());
        for file in &spec.files {
            assert_eq!(
                file.sha256.len(),
                64,
                "{} pins a non-sha256 digest for {}",
                spec.id,
                file.path
            );
            assert!(
                file.sha256
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "{} digest for {} is not lowercase hex",
                spec.id,
                file.path
            );
            assert!(file.bytes > 0);
            assert!(
                file.url.contains(&spec.revision),
                "url is not pinned to the revision"
            );
        }
    }
}

#[test]
fn manifest_pins_every_file_the_onnx_graphs_need() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    let visual_paths: Vec<&str> = manifest
        .visual
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    // ONNX external data for the text tower must sit beside the graph under exactly that name.
    assert!(visual_paths.contains(&"vision_model.onnx"));
    assert!(visual_paths.contains(&"text_model.onnx"));
    assert!(visual_paths.contains(&"text_model.onnx_data"));
    assert!(visual_paths.contains(&"tokenizer.json"));

    let text_paths: Vec<&str> = manifest
        .text
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert!(text_paths.contains(&"model.onnx"));
    assert!(text_paths.contains(&"tokenizer.json"));

    assert!(
        manifest.total_bytes() > 1_000_000_000,
        "pinned set is implausibly small"
    );
}

#[test]
fn manifest_rejects_an_empty_digest() {
    let json = r#"{
      "schemaVersion": 1,
      "generatedFrom": "test",
      "visual": {
        "id": "v", "baseModel": "b", "repository": "r", "revision": "abcdef1",
        "license": "Apache-2.0", "licenseUrl": "u", "embeddingDim": 8, "maxSequenceLength": 16,
        "queryPrefix": "", "directory": "v",
        "image": {"width": 8, "height": 8, "resample": "bicubic", "rescaleFactor": 0.00392157,
                  "mean": [0.5,0.5,0.5], "std": [0.5,0.5,0.5], "maxInputPixels": 1000},
        "files": [{"path": "m.onnx", "url": "https://example.invalid/m.onnx", "sha256": "", "bytes": 10}]
      },
      "text": {
        "id": "t", "baseModel": "b", "repository": "r", "revision": "abcdef1",
        "license": "Apache-2.0", "licenseUrl": "u", "embeddingDim": 8, "maxSequenceLength": 16,
        "queryPrefix": "p: ", "directory": "t",
        "files": [{"path": "m.onnx", "url": "https://example.invalid/m.onnx",
                   "sha256": "0000000000000000000000000000000000000000000000000000000000000000", "bytes": 10}]
      }
    }"#;
    let error = Manifest::from_json(json).expect_err("empty digest must be rejected");
    assert_eq!(error.code(), ErrorCode::ManifestInvalid);
    assert!(error.message().contains("sha256"), "{}", error.message());
}

#[test]
fn manifest_rejects_a_path_that_escapes_the_model_directory() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    let mut tampered = manifest.clone();
    tampered.visual.files[0].path = "../escape.onnx".to_string();
    let error = tampered
        .validate()
        .expect_err("escaping path must be rejected");
    assert_eq!(error.code(), ErrorCode::ManifestInvalid);
}

#[test]
fn manifest_rejects_a_spec_without_a_licence() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    let mut tampered = manifest.clone();
    tampered.text.license = String::new();
    let error = tampered
        .validate()
        .expect_err("missing licence must be rejected");
    assert!(error.message().contains("licence"), "{}", error.message());
}

#[test]
fn manifest_rejects_a_spec_without_image_preprocessing() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    let mut tampered = manifest.clone();
    tampered.visual.image = None;
    let error = tampered
        .validate()
        .expect_err("missing image block must be rejected");
    assert!(error.message().contains("image"), "{}", error.message());
}

#[test]
fn manifest_file_path_is_confined_under_the_model_root() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    let root = PathBuf::from("/tmp/hefty-root");
    let path = Manifest::file_path(&root, &manifest.visual, &manifest.visual.files[0]);
    assert!(path.starts_with(&root));
    assert!(path.to_string_lossy().contains(&manifest.visual.directory));
}

#[test]
fn model_status_and_progress_serialise_camel_case() {
    let status = ModelStatus {
        ready: true,
        downloading: false,
        progress: 0.5,
        message: "ok".to_string(),
    };
    let json = serde_json::to_string(&status).expect("serialise status");
    assert!(json.contains("\"ready\""), "{json}");
    assert!(json.contains("\"downloading\""), "{json}");
    assert!(json.contains("\"progress\""), "{json}");
    assert!(json.contains("\"message\""), "{json}");

    let progress = ModelProgress {
        downloaded_bytes: 5,
        total_bytes: 10,
        message: "half".to_string(),
    };
    let json = serde_json::to_string(&progress).expect("serialise progress");
    assert!(json.contains("\"downloadedBytes\""), "{json}");
    assert!(json.contains("\"totalBytes\""), "{json}");
    assert!((progress.fraction() - 0.5).abs() < 1e-6);
}

#[test]
fn progress_fraction_is_clamped_and_zero_safe() {
    let over = ModelProgress {
        downloaded_bytes: 20,
        total_bytes: 10,
        message: String::new(),
    };
    assert!((over.fraction() - 1.0).abs() < 1e-6);
    let zero = ModelProgress {
        downloaded_bytes: 0,
        total_bytes: 0,
        message: String::new(),
    };
    assert_eq!(zero.fraction(), 0.0);
}

#[test]
fn error_serialises_code_and_message_for_the_bridge() {
    let error = InferenceError::new(ErrorCode::ModelsMissing, "run prepare_models");
    let json = serde_json::to_string(&error).expect("serialise error");
    assert!(json.contains("\"code\":\"modelsMissing\""), "{json}");
    assert!(
        json.contains("\"message\":\"run prepare_models\""),
        "{json}"
    );
    assert_eq!(error.to_string(), "run prepare_models");
}

#[test]
fn every_error_code_has_a_stable_wire_name() {
    let codes = [
        (ErrorCode::ModelsMissing, "modelsMissing"),
        (ErrorCode::ChecksumMismatch, "checksumMismatch"),
        (ErrorCode::ModelUnreadable, "modelUnreadable"),
        (ErrorCode::ManifestInvalid, "manifestInvalid"),
        (ErrorCode::DownloadFailed, "downloadFailed"),
        (ErrorCode::ImageDecodeFailed, "imageDecodeFailed"),
        (ErrorCode::ImageTooLarge, "imageTooLarge"),
        (ErrorCode::EmptyInput, "emptyInput"),
        (ErrorCode::NotLoaded, "notLoaded"),
        (ErrorCode::UnexpectedModelOutput, "unexpectedModelOutput"),
        (ErrorCode::Io, "io"),
        (ErrorCode::Runtime, "runtime"),
    ];
    for (code, name) in codes {
        assert_eq!(code.as_str(), name);
        let json = serde_json::to_string(&code).expect("serialise code");
        assert_eq!(json, format!("\"{name}\""));
    }
}

#[test]
fn model_spec_image_block_is_optional_for_the_text_model() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    assert!(manifest.visual.image.is_some());
    assert!(manifest.text.image.is_none());
}

#[test]
fn declared_dimensions_differ_between_the_two_spaces() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    assert_ne!(
        manifest.visual.embedding_dim, manifest.text.embedding_dim,
        "visual and text spaces must not be accidentally interchangeable"
    );
}

#[test]
fn status_for_a_missing_root_is_not_ready_and_names_the_fix() {
    let root = temp_root("status-missing");
    let engine = hefty_inference::InferenceEngine::new(root.join("nope"));
    let status = engine.status();
    assert!(!status.ready);
    assert!(!status.downloading);
    // Still actionable, but it names the action in prose rather than reporting a per-file
    // "is not downloaded" error. `status` no longer reads the cache, so a per-file message would be
    // a claim it cannot support; the actionable truth is "not loaded, prepare then load".
    assert!(
        status.message.contains("Prepare models"),
        "message must name the action to take: {}",
        status.message
    );
    assert!(
        status.message.contains("not loaded"),
        "message must say the models are not loaded: {}",
        status.message
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn status_never_claims_the_cache_was_verified() {
    // Contract, docs/CONTRACTS.md: "Reverify pinned cache digests on load; do not hash the full
    // model cache on every progress poll." A readiness poll therefore may not report that files are
    // "verified on disk": it did not verify them. This asserts the negative half of the contract
    // with no model cache, so it costs nothing and runs on a fresh checkout.
    let root = temp_root("status-no-verify-claim");
    let engine = hefty_inference::InferenceEngine::new(root.join("nothing-here"));
    let status = engine.status();
    assert!(
        !status.ready,
        "no sessions are loaded, so ready must be false"
    );
    for forbidden in ["verified on disk", "are verified", "sha256"] {
        assert!(
            !status.message.contains(forbidden),
            "status must not claim cache verification ({forbidden:?}): {}",
            status.message
        );
    }
    assert!(
        status.message.contains("not loaded"),
        "unloaded status must say the models are not loaded: {}",
        status.message
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn many_readiness_polls_on_an_absent_root_stay_not_loaded() {
    // The real failure mode was a UI polling `status` on an interval. One hundred polls against a
    // root that does not exist must all agree, and none may report ready.
    let root = temp_root("status-many-polls");
    let engine = hefty_inference::InferenceEngine::new(root.join("still-not-here"));
    let mut first: Option<String> = None;
    for poll in 0..100 {
        let status = engine.status();
        assert!(
            !status.ready,
            "poll {poll} reported ready with no sessions loaded"
        );
        assert!(
            !status.downloading,
            "poll {poll} reported a download in flight"
        );
        assert_eq!(status.progress, 0.0, "poll {poll} reported progress");
        match &first {
            None => first = Some(status.message.clone()),
            Some(expected) => assert_eq!(
                &status.message, expected,
                "poll {poll} disagreed with poll 0, so readiness would flicker"
            ),
        }
    }
    assert!(
        first.expect("at least one poll").contains("not loaded"),
        "every poll must say the models are not loaded"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Ten readiness polls against the real, read-only 5 GB cache.
///
/// This is the case that motivated the change: a UI interval poll on a mounted, fully downloaded
/// cache. It asserts what must stay true, and deliberately does **not** assert a wall-clock bound.
/// A timing assertion on a shared machine is a flaky proxy for "did not read the files"; the load
/// count of the process is the direct evidence, and the absence of any hashing call from `status` is
/// established by the source-level call trace recorded alongside this test.
///
/// `#[ignore]`d because it needs the downloaded cache, so the ordinary gate stays meaningful on a
/// fresh checkout. Opting in without the cache **fails** rather than skipping.
/// Confirms `root` actually holds every pinned file, using metadata only.
///
/// Returns the sum of the *on-disk* lengths of the pinned files. This is a test-input prerequisite,
/// not a verification step: length and regular-file-ness prove the fixture is the multi-gigabyte
/// real cache, and prove nothing about integrity. Content verification stays where it belongs, in
/// `prepare_models` and `load`, and in the separate pinned-digest tests.
///
/// Kept in the test file rather than the crate because nothing in production needs it.
fn required_models_present(root: &std::path::Path) -> Result<u64, String> {
    let manifest = hefty_inference::Manifest::bundled().map_err(|e| e.message().to_string())?;
    let mut total = 0u64;
    for spec in [&manifest.visual, &manifest.text] {
        for file in &spec.files {
            let path = root.join(&spec.directory).join(&file.path);
            let meta = std::fs::metadata(&path).map_err(|e| format!("{}: {e}", file.path))?;
            assert!(meta.is_file(), "{} is not a regular file", file.path);
            assert_eq!(
                meta.len(),
                file.bytes,
                "{} is {} bytes on disk but the manifest pins {}",
                file.path,
                meta.len(),
                file.bytes
            );
            total += meta.len();
        }
    }
    Ok(total)
}

#[test]
#[ignore = "requires the verified public model cache; opt in explicitly"]
fn repeated_status_on_the_real_cache_stays_not_loaded_and_unverified() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models");
    // The test INPUT must actually be the multi-gigabyte cache. Summing manifest fields proves
    // nothing: a manifest describes a cache that may not exist, so that guard passed with the root
    // absent. This checks file metadata instead, before any readiness call.
    let on_disk = required_models_present(&root).expect(
        "this test needs the real downloaded cache; run it with --ignored against a populated \
         models/ directory",
    );
    assert!(
        on_disk > 5_000_000_000,
        "expected a multi-gigabyte cache on disk, found {on_disk} bytes of pinned files"
    );

    let engine = hefty_inference::InferenceEngine::new(root.clone());
    for poll in 0..10 {
        let status = engine.status();
        assert!(
            !status.ready,
            "poll {poll}: ready must stay false, nothing was loaded"
        );
        assert!(
            status.message.contains("not loaded"),
            "poll {poll}: {}",
            status.message
        );
        // The critical half: a poll that never hashed must not say the files are verified.
        assert!(
            !status.message.contains("verified"),
            "poll {poll} claimed verification without hashing: {}",
            status.message
        );
    }
    // Nothing in this test loaded a session, and nothing may have created or removed a file.
    assert!(
        !std::path::Path::new(&root)
            .join(".status-poll-artifact")
            .exists(),
        "a status poll must not write into the cache root"
    );
}

/// The prerequisite helper must reject a root with no pinned files.
///
/// Without this, the real-cache test above would report success even when the cache is absent,
/// because a manifest describes a cache that need not exist. Here the helper is pointed at an
/// explicitly empty project-local directory, so the failure path is executed rather than assumed.
///
/// Ordinary, not `#[ignore]`d: an empty directory needs no downloaded models, so this stays part of
/// the default gate on a fresh checkout.
#[test]
fn the_cache_prerequisite_rejects_an_empty_root() {
    let root = temp_root("cache-prerequisite-empty");
    let error = required_models_present(&root).expect_err("an empty root must not satisfy it");
    assert!(
        !error.is_empty(),
        "a failure must name the missing file so the reason is actionable"
    );
    // An existing but empty directory, and a path that does not exist at all, both fail.
    let _ = std::fs::remove_dir_all(&root);
    let absent = root.join("not-created");
    let error = required_models_present(&absent).expect_err("an absent root must not satisfy it");
    assert!(
        !error.is_empty(),
        "an absent root must report which file was missing"
    );
}

#[test]
fn construction_reads_nothing_and_never_fails() {
    // A root that does not exist must still construct cleanly.
    let engine = hefty_inference::InferenceEngine::new(PathBuf::from("/definitely/not/here"));
    assert_eq!(engine.model_root(), PathBuf::from("/definitely/not/here"));
    assert!(!engine.status().ready);
}

#[test]
fn embedding_before_load_is_a_typed_error_not_a_panic() {
    let root = temp_root("not-loaded");
    let mut engine = hefty_inference::InferenceEngine::new(root.clone());
    for result in [
        engine.embed_document("text"),
        engine.embed_text_query("query"),
        engine.embed_visual_query("query"),
    ] {
        let error = result.expect_err("unloaded engine must not embed");
        assert_eq!(error.code(), ErrorCode::NotLoaded);
        assert!(error.message().contains("load"), "{}", error.message());
    }
    // The image path is unreadable, so a decode error is also a legitimate typed answer; what must
    // not happen is a panic or a fabricated vector.
    match engine.embed_image(std::path::Path::new("/tmp/whatever.png")) {
        Err(error) => assert!(
            matches!(
                error.code(),
                ErrorCode::NotLoaded | ErrorCode::ImageDecodeFailed | ErrorCode::ModelsMissing
            ),
            "unexpected code {}",
            error.code().as_str()
        ),
        Ok(vector) => panic!("unloaded engine produced a {}-dim vector", vector.len()),
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn empty_input_is_rejected_before_any_model_access() {
    let root = temp_root("empty-input");
    let mut engine = hefty_inference::InferenceEngine::new(root.clone());
    // Deliberately unloaded: empty input must be caught first, proving no silent fallback.
    for result in [
        engine.embed_document("   "),
        engine.embed_text_query(""),
        engine.embed_visual_query("\t\n"),
    ] {
        let error = result.expect_err("empty input must be rejected");
        assert_eq!(error.code(), ErrorCode::EmptyInput);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_stub_file_with_the_right_size_is_still_a_checksum_mismatch() {
    let root = temp_root("stub");
    let manifest = Manifest::bundled().expect("bundled manifest");
    // Right size, wrong content: a size check alone must not be trusted.
    let dir = root.join(&manifest.text.directory);
    std::fs::create_dir_all(&dir).expect("create dir");
    let stub = vec![b'x'; usize::try_from(manifest.text.files[0].bytes).unwrap_or(16)];
    std::fs::write(dir.join(&manifest.text.files[0].path), &stub).expect("write stub");

    let error = Manifest::verify_spec_files(&root, &manifest.text)
        .expect_err("a stub file must not verify");
    assert_eq!(error.code(), ErrorCode::ChecksumMismatch);
    assert!(
        error.message().contains("prepare_models"),
        "{}",
        error.message()
    );

    let mut engine = hefty_inference::InferenceEngine::new(root.clone());
    let error = engine.load().expect_err("a stub model must not load");
    // The visual model's files are absent too, so the first reported failure may be either.
    assert!(
        matches!(
            error.code(),
            ErrorCode::ChecksumMismatch | ErrorCode::ModelsMissing
        ),
        "unexpected code {}",
        error.code().as_str()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_missing_file_is_reported_as_models_missing_not_a_checksum_failure() {
    let root = temp_root("missing-file");
    let manifest = Manifest::bundled().expect("bundled manifest");
    let error = Manifest::verify_spec_files(&root, &manifest.text)
        .expect_err("absent files must not verify");
    assert_eq!(error.code(), ErrorCode::ModelsMissing);
    assert!(
        error.message().contains("prepare_models"),
        "{}",
        error.message()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn model_spec_clone_and_equality_are_derived_correctly() {
    let manifest = Manifest::bundled().expect("bundled manifest");
    let cloned: ModelSpec = manifest.visual.clone();
    assert_eq!(cloned, manifest.visual);
    assert_ne!(cloned, manifest.text);
}
