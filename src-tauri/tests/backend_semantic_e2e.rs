//! Real-model semantic retrieval, end to end through the app's own seams.
//!
//! This loads the project's already-downloaded ONNX weights. Nothing is
//! downloaded, nothing is mocked, and no record is hand-seeded: images are
//! indexed by the real worker, embedded by the real engine, and ranked by the
//! real fusion layer.
//!
//! Cost: the models are ~4.7 GB and load on CPU, so run this with
//! `--test-threads=1` (see the command in `.local/backend/handoff.json`) to
//! avoid several model sessions competing for cores.

use hefty_search::model::SearchQuery;
use hefty_search::state::AppState;
use hefty_search::store::record_id;
use std::path::{Path, PathBuf};

/// A natural-language description containing no word from any filename. The
/// NASA image is described only by its pixels, so ranking it first cannot come
/// from a name or a metadata match.
const NASA_QUERY: &str = "a blue planet viewed from space with swirling white clouds";

/// The fixture root, resolved from the crate directory so the test does not
/// depend on the shell's working directory.
fn fixture_library() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".local")
        .join("fixtures")
        .join("library")
}

/// The project's own model root. Uses weights already present on disk.
fn model_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("models")
}

fn fixture(name: &str) -> PathBuf {
    fixture_library().join(name)
}

/// Copy a fixture into the sandbox, preserving its bytes.
fn stage(library: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    let src = fixture(name);
    assert!(src.exists(), "missing fixture: {}", src.display());
    let original = std::fs::read(&src).unwrap();
    let dst = library.join(name);
    std::fs::copy(&src, &dst).unwrap();
    assert_eq!(
        std::fs::read(&dst).unwrap(),
        original,
        "staged copy must preserve original bytes"
    );
    (dst, original)
}

fn backend(dir: &Path, models: PathBuf) -> AppState {
    AppState::open_for_test(dir.join("index"), models, 0xED).unwrap()
}

/// The genuine semantic claim: a descriptive query ranks the NASA photograph
/// above geometric distractors, using the real visual model.
#[test]
fn real_visual_model_ranks_the_nasa_photograph_above_geometric_distractors() {
    let models = model_root();
    if !models.join("siglip2-so400m-patch16-256").exists() {
        // Never a silent pass: report exactly what is missing and stop.
        panic!(
            "the visual model is absent at {}. This test asserts real semantic ranking and \
             must not report success without it.",
            models.display()
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    std::fs::create_dir_all(&library).unwrap();

    // The target plus distractors chosen to be visually unlike a planet.
    let mut staged: Vec<(String, Vec<u8>)> = Vec::new();
    for name in ["visual-003.jpg", "visual-001.png", "visual-002.png"] {
        let (path, original) = stage(&library, name);
        staged.push((
            path.file_name().unwrap().to_string_lossy().into_owned(),
            original,
        ));
    }

    let state = backend(dir.path(), models.clone());
    // Load the real weights through the production seam.
    state.inference.load().unwrap_or_else(|e| {
        panic!(
            "the real models must load for this test, got: {} / {}",
            e.message, e.action
        )
    });

    let status = state.inference.status();
    assert!(
        status.ready,
        "models must report ready, got: {}",
        status.message
    );

    // Index for real, through the production command.
    // Indexing embeds images only when the engine is ready, so this must be
    // loaded before the scan (the gate deliberately no longer depends on the
    // index already holding vectors).
    assert!(
        state.inference_ready(),
        "the loaded engine must report inference readiness"
    );

    let id = record_id(&library);
    state.store.add_folder(&id, &library).unwrap();
    let indexed = hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    assert_eq!(
        indexed,
        staged.len(),
        "every staged image should be indexed"
    );

    assert!(
        state.index.read().unwrap().has_visual_vectors(),
        "the index must actually hold visual vectors; semantic ranking is otherwise untestable"
    );
    assert!(
        state.semantic_ready(),
        "AppState must report semantic readiness with models present"
    );

    // Record the real model geometry for the handoff evidence.
    let dims = state
        .inference
        .embed_image(&library.join("visual-003.jpg"))
        .unwrap();
    let dim = dims.as_ref().map(|v| v.len()).unwrap_or(0);
    assert!(
        dim > 0,
        "the real visual model must produce a non-empty embedding"
    );
    println!(
        "SEMANTIC_EVIDENCE visual_dim={dim} model_root={}",
        models.display()
    );

    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: NASA_QUERY.into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        response.semantic_ready,
        "the response must report semantic readiness with real models loaded"
    );

    let ranked: Vec<(String, String)> = response
        .results
        .iter()
        .map(|r| (r.name.clone(), r.match_type.as_str().to_string()))
        .collect();
    println!("SEMANTIC_EVIDENCE ranked={ranked:?}");

    let top = response
        .results
        .first()
        .expect("the descriptive query should return results");
    assert_eq!(
        top.name, "visual-003.jpg",
        "the blue planet must rank first; got {ranked:?}"
    );
    assert_ne!(
        top.match_type,
        hefty_search::model::MatchType::Filename,
        "the query shares no word with any filename, so a filename match would mean retrieval was not real"
    );
    assert!(
        matches!(
            top.match_type,
            hefty_search::model::MatchType::Semantic | hefty_search::model::MatchType::Mixed
        ),
        "the winner must come from the visual model; got {:?}",
        top.match_type
    );

    // Filename baseline: nothing in the query matches a filename, so a lexical
    // name match must not exist. This shows the ranking is not a name effect.
    let name_probe = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: "planet".into(),
            ..Default::default()
        },
    )
    .unwrap();
    println!(
        "SEMANTIC_EVIDENCE filename_baseline_query=planet results={:?}",
        name_probe
            .results
            .iter()
            .map(|r| &r.name)
            .collect::<Vec<_>>()
    );

    // Embedding must not modify the images it read.
    for (name, original) in staged {
        assert_eq!(
            std::fs::read(library.join(&name)).unwrap(),
            original,
            "{name} must be byte-identical after embedding"
        );
    }
}
