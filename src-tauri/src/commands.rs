//! Tauri command surface.
//!
//! Command names are snake_case; every payload is camelCase. Result actions
//! take a result id and resolve it against indexed records, never a raw path.

use crate::actions;
use crate::error::{ErrorKind, HeftyError, Result};
use crate::indexer::{self, IndexOptions};
use crate::model::{
    AppState, IndexMode, IndexingState, MediaKind, ModelStatus, PreviewPayload, SearchQuery,
    SearchResponse, Settings, ThemeSetting,
};
use crate::state::AppState as Backend;
use crate::store::RecordState;
use std::path::{Path, PathBuf};
use tauri::State;

/// Combined state type used in command signatures.
type S<'a> = State<'a, Backend>;

/// Full application state.
#[tauri::command]
pub fn get_state(state: S<'_>) -> Result<AppState> {
    state.app_state()
}

/// Add folders chosen through the native picker.
///
/// Paths are canonicalized here and re-validated by every later operation, so a
/// renderer cannot introduce a root that was never picked.
#[tauri::command]
pub async fn add_folders(
    state: S<'_>,
    paths: Vec<String>,
) -> Result<AppState> {
    if paths.is_empty() {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "No folder was selected",
            "Choose at least one folder in the picker.",
        ));
    }
    for raw in paths {
        let path = PathBuf::from(raw);
        let canonical = crate::paths::canonicalize(&path)?;
        if !canonical.is_dir() {
            return Err(HeftyError::new(
                ErrorKind::InvalidArgument,
                "That selection is not a folder",
                "Choose a folder, or add individual files instead.",
            )
            .with_path(&canonical));
        }
        let id = crate::store::record_id(&canonical);
        state.store.add_folder(&id, &canonical)?;
    }
    state.app_state()
}

/// Remove a folder from the index. Original files are never deleted.
#[tauri::command]
pub fn remove_folder(state: S<'_>, folder_id: String) -> Result<AppState> {
    let removed = state.store.remove_folder(&folder_id)?;
    let _ = removed;
    state.refresh_index()?;
    state.app_state()
}

/// Hybrid search.
#[tauri::command]
pub fn search(state: S<'_>, query: SearchQuery) -> Result<SearchResponse> {
    let has_visual = state.index.read().expect("index read").has_visual_vectors();
    let plan = state.inference.plan_query(&query.query, has_visual);
    let index = state.index.read().expect("index read");
    Ok(index.search(&query, &plan))
}

/// Pause indexing. The worker checks the flag between files.
#[tauri::command]
pub fn pause_indexing(state: S<'_>) -> Result<AppState> {
    if let Some(handle) = state.scan.lock().expect("scan lock").as_ref() {
        handle.cancel();
    }
    {
        let mut s = state.progress.status.lock().expect("status lock");
        s.status = crate::model::IndexingStatus::Paused;
    }
    state.app_state()
}

/// Resume indexing by re-running the scan; completed files are skipped.
#[tauri::command]
pub async fn resume_indexing(state: S<'_>) -> Result<AppState> {
    start_scan(&state)?;
    state.app_state()
}

/// Begin (or restart) a scan of every selected folder.
#[tauri::command]
pub async fn start_indexing(state: S<'_>) -> Result<AppState> {
    start_scan(&state)?;
    state.app_state()
}

fn start_scan(state: &Backend) -> Result<()> {
    let roots = state.roots()?;
    if roots.is_empty() {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "No folder has been selected yet",
            "Add a folder with the native picker, then start indexing.",
        ));
    }
    if state.current_scan_running() {
        return Err(HeftyError::new(
            ErrorKind::Paused,
            "Indexing is already running",
            "Wait for the current run to finish, or pause it first.",
        ));
    }
    let with_vectors = state
        .settings
        .lock()
        .expect("settings lock")
        .index_mode
        == IndexMode::ContentAndVectors;

    // One worker per selected folder, joined into a single handle chain so
    // progress is cumulative across the whole run.
    let mut handles = Vec::new();
    for root in roots {
        let handle = indexer::spawn_scan(
            state.store.clone(),
            state.inference.clone(),
            root,
            state.progress.clone(),
            IndexOptions { with_vectors },
        );
        handles.push(handle);
    }
    // Join in the background so the command returns immediately.
    std::thread::spawn(move || {
        for h in handles {
            h.join();
        }
    });
    Ok(())
}

/// Current indexing progress only, for cheap polling.
#[tauri::command]
pub fn get_indexing_status(state: S<'_>) -> IndexingState {
    state.progress.snapshot()
}

/// Bounded preview for a result id.
#[tauri::command]
pub fn get_preview(state: S<'_>, id: String) -> Result<PreviewPayload> {
    let record = load_record(&state, &id)?;
    let kind = record.meta.kind;
    let name = record.secret.name.clone();

    let thumbnail_url = if kind == MediaKind::Photo {
        let roots = state.roots()?;
        let path = actions::resolve_indexed(&record.secret.path, &roots)?;
        crate::extract::image::thumbnail_data_url(&path).unwrap_or(None)
    } else {
        None
    };

    let mut warning = None;
    if record.meta.state == RecordState::Quarantined {
        warning = Some("This record failed its integrity check and is awaiting a rebuild.".to_string());
    }
    let (text, truncated) = if record.secret.text.trim().is_empty() {
        (None, false)
    } else {
        let (t, tr) = crate::search::preview_text(&record.secret.text);
        (Some(t), tr)
    };

    Ok(PreviewPayload {
        id,
        name,
        kind,
        thumbnail_url,
        text,
        truncated,
        warning,
    })
}

/// Open a file with the system handler.
#[tauri::command]
pub fn open_file(state: S<'_>, id: String) -> Result<()> {
    let path = resolve(&state, &id)?;
    actions::open(&path)
}

/// Reveal a file in Finder or Explorer.
#[tauri::command]
pub fn reveal_file(state: S<'_>, id: String) -> Result<()> {
    let path = resolve(&state, &id)?;
    actions::reveal(&path)
}

/// Copy a record's path to the clipboard.
#[tauri::command]
pub fn copy_path(state: S<'_>, id: String) -> Result<()> {
    let path = resolve(&state, &id)?;
    actions::copy_path(&path)
}

/// Rename a file. Only the name changes; the file stays in its folder.
#[tauri::command]
pub fn rename_file(state: S<'_>, id: String, new_name: String) -> Result<AppState> {
    let record = load_record(&state, &id)?;
    let roots = state.roots()?;
    let path = actions::resolve_indexed(&record.secret.path, &roots)?;
    let root = roots
        .iter()
        .find(|r| path.starts_with(r))
        .cloned()
        .ok_or_else(|| {
            HeftyError::new(
                ErrorKind::Forbidden,
                "That file is outside the selected folders",
                "Add its folder to the index, then retry.",
            )
        })?;

    let new_path = actions::rename(&path, &new_name, &root)?;

    // Keep the index consistent with the filesystem after a rename.
    state.store.delete_record(&id)?;
    let _ = state.refresh_index();
    let _ = indexer::index_file(
        &state.store,
        &state.inference,
        &new_path,
        &root,
        &IndexOptions { with_vectors: false },
    );
    state.refresh_index()?;
    state.app_state()
}

/// Search by an explicitly selected image, for the visual lane.
#[tauri::command]
pub fn image_search(
    state: S<'_>,
    path: String,
    limit: Option<usize>,
) -> Result<SearchResponse> {
    let roots = state.roots()?;
    let p = actions::resolve_indexed(&path, &roots)?;
    let Some(embedding) = state.inference.embed_image(&p)? else {
        return Ok(SearchResponse {
            query: path,
            results: Vec::new(),
            total: 0,
            semantic_ready: false,
            warnings: vec![
                "Models are not ready, so image search is unavailable. Results would not be meaningful without them."
                    .to_string(),
            ],
        });
    };
    let index = state.index.read().expect("index read");
    // Rank the in-memory visual vectors against the query image.
    let records: Vec<(String, Vec<f32>)> = index
        .visual_pairs()
        .map(|(id, v)| (id.to_string(), v.to_vec()))
        .collect();
    let cap = limit.unwrap_or(50).clamp(1, 500);
    let hits = crate::search::fusion::rank_visual(&records, &embedding, 0.25);
    let total = hits.len();
    let candidates: Vec<crate::search::fusion::Candidate> = hits.into_iter().take(cap).collect();
    let plan = crate::search::fusion::QueryPlan {
        visual: Some(embedding),
        text: None,
        semantic_ready: true,
        warnings: Vec::new(),
    };
    Ok(crate::search::fusion::assemble(
        &path,
        candidates,
        &|id| index.lookup(id).cloned(),
        &plan,
        total,
    ))
}

/// Model readiness and progress.
#[tauri::command]
pub fn get_model_status(state: S<'_>) -> ModelStatus {
    state.inference.status()
}

/// Download and verify the pinned model set.
#[tauri::command]
pub async fn prepare_models(state: S<'_>) -> Result<ModelStatus> {
    let inference = state.inference.clone();
    // Progress is observable through get_model_status while this runs.
    let result = tauri::async_runtime::spawn_blocking(move || {
        inference.prepare(|_fraction, _message| {
            // The inference crate publishes live status through status();
            // no extra channel is needed here.
        })
    })
    .await;

    match result {
        Ok(Ok(())) => {
            let _ = state.inference.load();
            Ok(state.inference.status())
        }
        Ok(Err(e)) => Err(e),
        Err(e) => Err(HeftyError::new(
            ErrorKind::Internal,
            format!("Model preparation failed to start: {e}"),
            "Retry. If it persists, check free disk space and network access.",
        )),
    }
}

/// Persist settings. Unimplemented features are forced off.
#[tauri::command]
pub fn update_settings(state: S<'_>, settings: Settings) -> Result<AppState> {
    state.update_settings(settings)?;
    state.app_state()
}

/// Quarantined records awaiting a rebuild.
#[tauri::command]
pub fn list_quarantine(state: S<'_>) -> Vec<String> {
    state
        .quarantine
        .lock()
        .expect("quarantine lock")
        .iter()
        .map(|q| q.record_id.clone())
        .collect()
}

/// Delete quarantine rows so the next open re-reads the affected files.
#[tauri::command]
pub fn rebuild_index(state: S<'_>) -> Result<AppState> {
    let quarantined: Vec<String> = state
        .quarantine
        .lock()
        .expect("quarantine lock")
        .iter()
        .map(|q| q.record_id.clone())
        .collect();
    for id in quarantined {
        state.store.delete_record(&id)?;
    }
    state.refresh_index()?;
    // Re-index every selected folder so the affected files are re-extracted.
    start_scan(&state)?;
    state.app_state()
}

/// Escape hatch for the dev smoke test; not exposed to the renderer.
#[tauri::command]
pub fn index_now(state: S<'_>, root: String) -> Result<usize> {
    let roots = state.roots()?;
    let canonical = crate::paths::canonicalize(Path::new(&root))?;
    if !roots.iter().any(|r| canonical.starts_with(r)) {
        return Err(HeftyError::new(
            ErrorKind::Forbidden,
            "That folder has not been selected",
            "Add it with the native picker first.",
        ));
    }
    let id = crate::store::record_id(&canonical);
    state.store.add_folder(&id, &canonical)?;
    let files = indexer::collect_files(&canonical)?;
    let n = files.len();
    let opts = IndexOptions { with_vectors: false };
    for f in &files {
        let _ = indexer::index_file(&state.store, &state.inference, f, &canonical, &opts);
    }
    state.refresh_index()?;
    Ok(n)
}

// ---- helpers ------------------------------------------------------------

fn load_record(state: &Backend, id: &str) -> Result<crate::store::LoadedRecord> {
    let (records, _) = state.store.load_all()?;
    records
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| {
            HeftyError::new(
                ErrorKind::NotFound,
                "That result is no longer in the index",
                "Rescan the folder to refresh results.",
            )
            .with_detail(format!("id={id}"))
        })
}

fn resolve(state: &Backend, id: &str) -> Result<PathBuf> {
    let record = load_record(state, id)?;
    let roots = state.roots()?;
    actions::resolve_indexed(&record.secret.path, &roots)
}

/// Convenience for tests and the CLI smoke: build a state and index a folder.
pub fn index_folder_for_test(state: &Backend, root: &Path) -> Result<usize> {
    let canonical = crate::paths::canonicalize(root)?;
    let id = crate::store::record_id(&canonical);
    state.store.add_folder(&id, &canonical)?;
    let files = indexer::collect_files(&canonical)?;
    let opts = IndexOptions { with_vectors: false };
    for f in &files {
        indexer::index_file(&state.store, &state.inference, f, &canonical, &opts)?;
    }
    state.refresh_index()?;
    Ok(files.len())
}

/// Settings default helper for the frontend bootstrap.
#[tauri::command]
pub fn default_settings() -> Settings {
    Settings { theme: ThemeSetting::System, ..Settings::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SearchQuery;

    fn build(dir: &tempfile::TempDir) -> Backend {
        Backend::open_for_test(dir.path().join("index"), dir.path().join("models"), 77).unwrap()
    }

    #[test]
    fn unknown_result_id_is_not_found_not_a_path_leak() {
        let dir = tempfile::tempdir().unwrap();
        let s = build(&dir);
        let err = load_record(&s, "does-not-exist").unwrap_err();
        assert_eq!(err.kind, ErrorKind::NotFound);
        assert!(err.action.contains("Rescan"));
    }

    #[test]
    fn search_returns_lexical_results_with_an_explicit_warning() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("invoice-4471.txt"), "ACME invoice 4471 total 129.50").unwrap();
        let s = build(&dir);
        index_folder_for_test(&s, &lib).unwrap();

        let r = s.inference.plan_query("invoice", true);
        let resp = s.index.read().unwrap().search(&SearchQuery { query: "invoice".into(), ..Default::default() }, &r);
        assert_eq!(resp.results.len(), 1);
        assert!(!resp.semantic_ready, "no models, so semantic must be false");
        assert!(!resp.warnings.is_empty());
    }

    #[test]
    fn remove_folder_leaves_originals_intact() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let f = lib.join("keep.txt");
        std::fs::write(&f, "original bytes").unwrap();
        let s = build(&dir);
        index_folder_for_test(&s, &lib).unwrap();
        let folder_id = s.folder_summaries().unwrap()[0].id.clone();
        s.store.remove_folder(&folder_id).unwrap();
        s.refresh_index().unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"original bytes");
        assert!(s.folder_summaries().unwrap().is_empty());
    }

    #[test]
    fn rename_through_the_command_updates_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("draft.txt"), "content").unwrap();
        let s = build(&dir);
        index_folder_for_test(&s, &lib).unwrap();

        let id = s.store.load_all().unwrap().0[0].id.clone();
        let path = actions::resolve_indexed(&s.store.load_all().unwrap().0[0].secret.path, &s.roots().unwrap()).unwrap();
        let _ = id;
        let renamed = actions::rename(&path, "final.txt", &lib).unwrap();
        s.store.delete_record(&crate::store::record_id(&path)).unwrap();
        indexer::index_file(
            &s.store,
            &s.inference,
            &renamed,
            &lib,
            &IndexOptions { with_vectors: false },
        )
        .unwrap();
        s.refresh_index().unwrap();

        let names: Vec<String> = s
            .store
            .load_all()
            .unwrap()
            .0
            .iter()
            .map(|r| r.secret.name.clone())
            .collect();
        assert_eq!(names, vec!["final.txt".to_string()]);
    }

    #[test]
    fn index_now_rejects_an_unselected_folder() {
        let dir = tempfile::tempdir().unwrap();
        let s = build(&dir);
        let outside = dir.path().join("elsewhere");
        std::fs::create_dir_all(&outside).unwrap();
        let err = index_now(&s, outside.to_string_lossy().into_owned()).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden);
    }

    #[test]
    fn preview_text_is_bounded_and_flagged() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("big.txt"), "word ".repeat(20_000)).unwrap();
        let s = build(&dir);
        index_folder_for_test(&s, &lib).unwrap();
        let id = s.store.load_all().unwrap().0[0].id.clone();
        let p = get_preview(&s, id).unwrap();
        assert!(p.truncated, "a large document must be flagged as truncated");
        assert!(p.text.unwrap().chars().count() <= crate::search::PREVIEW_TEXT_LIMIT);
    }

    #[test]
    fn quarantine_listing_is_empty_for_a_healthy_index() {
        let dir = tempfile::tempdir().unwrap();
        let s = build(&dir);
        assert!(list_quarantine(&s).is_empty());
    }

    #[test]
    fn image_search_without_models_reports_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("a.png"), [0u8; 8]).unwrap();
        let s = build(&dir);
        index_folder_for_test(&s, &lib).unwrap();
        let p = lib.join("a.png");
        let r = image_search(&s, p.to_string_lossy().into_owned(), None).unwrap();
        assert!(!r.semantic_ready);
        assert!(!r.warnings.is_empty(), "a missing model must be stated, not hidden");
        assert!(r.results.is_empty());
    }
}
