//! Production state serialization under MockRuntime, not a rendered webview.
//! Source indexing is real and lexical-only; no watcher or model is loaded.

use frontend_ipc_probe::{build_app, invoke, scratch_root};
use serde_json::json;
use tauri::Manager;

#[test]
fn published_corpus_revision_crosses_the_production_state_wrapper() {
    let directory = tempfile::tempdir_in(scratch_root()).unwrap();
    let library = directory.path().join("library");
    std::fs::create_dir(&library).unwrap();
    let source = library.join("notes.txt");
    let bytes = b"explicitly selected lexical publication fixture";
    std::fs::write(&source, bytes).unwrap();
    let app = build_app(
        directory.path().join("index"),
        directory.path().join("missing-models"),
    );
    let initial = invoke(&app, "get_state", json!({})).unwrap();
    let initial_revision = initial["corpusRevision"].as_u64().unwrap();
    assert_eq!(initial_revision, 1);
    assert_eq!(initial["models"]["ready"], false);

    let state = app.state::<hefty_search::state::AppState>();
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    let published = invoke(&app, "get_state", json!({})).unwrap();
    let published_revision = published["corpusRevision"].as_u64().unwrap();
    assert!(published_revision > initial_revision);
    assert_eq!(published["folders"][0]["fileCount"], 1);
    let unchanged = invoke(&app, "get_state", json!({})).unwrap();
    assert_eq!(unchanged["corpusRevision"], published["corpusRevision"]);

    let patched = invoke(
        &app,
        "update_settings",
        json!({ "settings": { "reducedMotion": true } }),
    )
    .unwrap();
    assert_eq!(patched["corpusRevision"], published["corpusRevision"]);
    assert_eq!(patched["settings"]["reducedMotion"], true);
    assert_eq!(std::fs::read(source).unwrap(), bytes);
}
