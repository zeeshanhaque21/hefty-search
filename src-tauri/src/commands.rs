//! Tauri command surface.
//!
//! Command names are snake_case; every payload is camelCase. Argument and return
//! shapes are pinned to `src/lib/tauriBackend.ts` and `src/lib/types.ts`, which
//! are the consuming side of this boundary.
//!
//! Result actions take an opaque `resultId` and resolve it against indexed
//! records. No command accepts an arbitrary source path except `image_search`,
//! which requires an explicitly chosen image inside a selected root.

use crate::actions;
use crate::error::{ErrorKind, HeftyError, Result};
use crate::indexer::{self, IndexOptions};
use crate::model::{
    iso8601, AppState, ImageSearchQuery, IndexingState, IndexingStatus, MediaKind, ModelStatus,
    PreviewDetail, PreviewPayload, PreviewTextKind, SearchQuery, SearchResponse, SettingsPatch,
};
use crate::state::AppState as Backend;
use crate::store::{RecordState, StoredRecordLite};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

/// Combined state type used in command signatures.
type S<'a> = State<'a, Backend>;

/// Full application state.
#[tauri::command]
pub fn get_state(state: S<'_>) -> Result<AppState> {
    app_state_of(&state)
}

/// Add folders chosen through the native picker.
///
/// Paths arrive from `tauri-plugin-dialog`; they are canonicalized here and
/// re-validated by every later operation, so a renderer cannot introduce a root
/// that was never picked.
#[tauri::command]
pub fn add_folders(app: AppHandle, state: S<'_>, paths: Vec<String>) -> Result<AppState> {
    let result = add_folders_impl(&state, paths)?;
    // Keep live watches in step with the selection. `AppHandle` is injected by
    // Tauri, so the IPC contract the frontend sees is unchanged.
    if let Some(w) = app.try_state::<crate::watcher::WatchController>() {
        w.sync_to_selected_roots();
    }
    Ok(result)
}

/// Implementation behind `add_folders`, callable without a Tauri `State`.
pub fn add_folders_impl(state: &Backend, paths: Vec<String>) -> Result<AppState> {
    if paths.is_empty() {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "No folder was selected",
            "Choose at least one folder in the picker.",
        ));
    }
    for raw in &paths {
        let canonical = crate::paths::canonicalize(Path::new(raw))?;
        if !canonical.is_dir() {
            return Err(HeftyError::new(
                ErrorKind::InvalidArgument,
                "That selection is not a folder",
                "Choose a folder to search.",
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
pub fn remove_folder(app: AppHandle, state: S<'_>, folder_id: String) -> Result<AppState> {
    // Revoke the watch FIRST, so a notification already queued for this folder
    // cannot re-index it while the removal is still in progress.
    if let Some(w) = app.try_state::<crate::watcher::WatchController>() {
        w.unwatch(&folder_id);
    }
    remove_folder_impl(&state, folder_id)
}

/// Implementation behind `remove_folder`.
pub fn remove_folder_impl(state: &Backend, folder_id: String) -> Result<AppState> {
    state.store.remove_folder(&folder_id)?;
    state.refresh_index()?;
    state.app_state()
}

/// Hybrid search.
#[tauri::command]
pub fn search(state: S<'_>, query: SearchQuery) -> Result<SearchResponse> {
    search_impl(&state, query)
}

/// Implementation behind `search`.
pub fn search_impl(state: &Backend, query: SearchQuery) -> Result<SearchResponse> {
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
        s.status = IndexingStatus::Paused;
        s.current_file = None;
    }
    state.app_state()
}

/// Resume indexing. Completed files are skipped, so this is cheap after a pause.
#[tauri::command]
pub fn resume_indexing(state: S<'_>) -> Result<AppState> {
    start_scan(&state)?;
    state.app_state()
}

/// Begin (or restart) a scan of every selected folder.
#[tauri::command]
pub fn start_indexing(state: S<'_>) -> Result<AppState> {
    start_scan(&state)?;
    state.app_state()
}

/// Current indexing progress only, for cheap polling.
#[tauri::command]
pub fn get_indexing_status(state: S<'_>) -> IndexingState {
    state.progress.snapshot()
}

/// Bounded preview for a result id.
#[tauri::command]
pub fn get_preview(state: S<'_>, result_id: String) -> Result<PreviewPayload> {
    get_preview_impl(&state, result_id)
}

/// Implementation behind `get_preview`.
pub fn get_preview_impl(state: &Backend, result_id: String) -> Result<PreviewPayload> {
    let record = load_record(state, &result_id)?;
    let path = resolve(state, &record)?;
    let occurrence_ts = occurrence_start(state, &result_id);

    // Only photos get an inline thumbnail; the payload is bounded and base64
    // data-URL scoped to this one record, never an arbitrary path.
    let mut local_url = if record.meta.kind == MediaKind::Photo {
        crate::extract::image::thumbnail_data_url(&path).unwrap_or(None)
    } else {
        None
    };
    // Audio and video get a playable source URL instead of an inline image. It
    // is an opaque scheme plus the already-opaque result id, so no filesystem
    // path appears in the URL or in any log line derived from it. The protocol
    // handler re-checks that the id still resolves to an indexed file inside a
    // selected root before it reads a single byte.
    if matches!(record.meta.kind, MediaKind::Audio | MediaKind::Video) {
        local_url = Some(crate::media::media_url(&result_id));
    }

    // A frame occurrence already carries its sealed, bounded JPEG. It is
    // re-encoded at read time into a data URL; the bytes are never re-decoded
    // from the source video and no ASR runs again for a preview.
    let mut thumbnail_url = None;
    if occurrence_ts.is_some() {
        if let Some(thumb) = occurrence_thumbnail_data_url(state, &result_id) {
            thumbnail_url = Some(thumb);
        }
    }

    // Preview text. For a media occurrence the words live in the encrypted
    // occurrence, not in the file row: the file row is deliberately empty so the
    // same words cannot match twice, once as a whole file and once per span.
    // Reading only the file row therefore reported `none` for every audio and
    // video hit, hiding the transcript the user had just matched. The occurrence
    // is read through the same trusted resolver that already validated the id,
    // and it is the cached span, so no ASR runs for a preview.
    //
    // A bare file id has no single span and there is no defined whole-file
    // aggregation policy, so it reports none rather than inventing one.
    let occurrence_text = occurrence_transcript(state, &result_id);
    let (text, text_kind, truncated) = match occurrence_text {
        Some(span) => {
            let (t, cut) = crate::search::preview_text(&span);
            let kind = if cut {
                PreviewTextKind::Partial
            } else {
                PreviewTextKind::Text
            };
            (Some(t), Some(kind), cut)
        }
        None if !record.secret.text.trim().is_empty() => {
            let (t, cut) = crate::search::preview_text(&record.secret.text);
            let kind = if cut {
                PreviewTextKind::Partial
            } else {
                PreviewTextKind::Text
            };
            (Some(t), Some(kind), cut)
        }
        None => (None, Some(PreviewTextKind::None), false),
    };

    let mut details = vec![PreviewDetail {
        label: "Folder".to_string(),
        value: path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }];
    if record.secret.ocr {
        details.push(PreviewDetail {
            label: "Text source".to_string(),
            value: "OCR (recognised from the image)".to_string(),
        });
    }
    if let Some(w) = &record.secret.warning {
        details.push(PreviewDetail {
            label: "Note".to_string(),
            value: w.clone(),
        });
    }
    if record.meta.state == RecordState::Quarantined {
        details.push(PreviewDetail {
            label: "Integrity".to_string(),
            value: "This record failed its integrity check. Run Rebuild index to re-extract it."
                .to_string(),
        });
    }

    Ok(PreviewPayload {
        id: result_id,
        path: record.secret.path.clone(),
        name: record.secret.name.clone(),
        kind: record.meta.kind,
        mime_type: Some(crate::search::mime_for(&record.secret.extension).to_string()),
        size_bytes: Some(record.meta.size_bytes),
        modified_at: Some(iso8601(record.meta.modified_unix)),
        created_at: created_at_for(&record),
        timestamp_seconds: occurrence_ts,
        width: record.secret.width,
        height: record.secret.height,
        text,
        text_kind,
        local_url,
        thumbnail_url,
        truncated: Some(truncated),
        details: Some(details),
    })
}

/// Open a file with the system handler.
#[tauri::command]
pub fn open_file(state: S<'_>, result_id: String) -> Result<()> {
    open_file_impl(&state, result_id)
}

/// Implementation behind `open_file`.
pub fn open_file_impl(state: &Backend, result_id: String) -> Result<()> {
    actions::open(&resolve(state, &load_record(state, &result_id)?)?)
}

/// Reveal a file in Finder or Explorer.
#[tauri::command]
pub fn reveal_file(state: S<'_>, result_id: String) -> Result<()> {
    reveal_file_impl(&state, result_id)
}

/// Implementation behind `reveal_file`.
pub fn reveal_file_impl(state: &Backend, result_id: String) -> Result<()> {
    actions::reveal(&resolve(state, &load_record(state, &result_id)?)?)
}

/// Copy a record's path to the clipboard.
#[tauri::command]
pub fn copy_path(state: S<'_>, result_id: String) -> Result<()> {
    copy_path_impl(&state, result_id)
}

/// Implementation behind `copy_path`.
pub fn copy_path_impl(state: &Backend, result_id: String) -> Result<()> {
    actions::copy_path(&resolve(state, &load_record(state, &result_id)?)?)
}

/// Rename a file. Only the name changes; the file stays in its folder.
#[tauri::command]
pub fn rename_file(state: S<'_>, result_id: String, new_name: String) -> Result<AppState> {
    let record = load_record(&state, &result_id)?;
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

    // Keep the index consistent with the filesystem after a rename: drop the
    // old row, then re-index under the new path.
    state.store.delete_record(&result_id)?;
    indexer::index_file(
        &state.store,
        &state.inference,
        &state.media,
        &new_path,
        &root,
        &IndexOptions {
            with_vectors: false,
        },
        &|| false,
    )?;
    state.refresh_index()?;
    state.app_state()
}

/// Search by an explicitly selected image.
///
/// `screenCapture` is accepted but not implemented: it reports that fact rather
/// than quietly returning nothing.
#[tauri::command]
pub fn image_search(state: S<'_>, request: ImageSearchQuery) -> Result<SearchResponse> {
    image_search_impl(&state, request)
}

/// Implementation behind `image_search`.
pub fn image_search_impl(state: &Backend, request: ImageSearchQuery) -> Result<SearchResponse> {
    if request.screen_capture == Some(true) {
        return Ok(SearchResponse {
            query: request.query.unwrap_or_default(),
            results: Vec::new(),
            total: 0,
            semantic_ready: false,
            warnings: vec![
                "Screen capture search is not implemented yet. Choose an image file instead."
                    .to_string(),
            ],
        });
    }
    let Some(raw) = request.image_path.clone() else {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "No image was provided",
            "Choose an image file to search by.",
        ));
    };
    let roots = state.roots()?;
    let p = actions::resolve_indexed(&raw, &roots)?;

    let Some(embedding) = state.inference.embed_image(&p)? else {
        return Ok(SearchResponse {
            query: raw,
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
    let records: Vec<(String, Vec<f32>)> = index
        .visual_pairs()
        .map(|(id, v)| (id.to_string(), v.to_vec()))
        .collect();
    let cap = request.limit.unwrap_or(50).clamp(1, 500);
    // Share the calibrated floor with the main visual query path.
    let hits =
        crate::search::fusion::rank_visual(&records, &embedding, crate::search::VISUAL_MATCH_FLOOR);
    let total = hits.len();
    let candidates: Vec<crate::search::fusion::Candidate> = hits.into_iter().take(cap).collect();
    let plan = crate::search::fusion::QueryPlan {
        visual: Some(embedding),
        text: None,
        semantic_ready: true,
        warnings: Vec::new(),
    };
    Ok(crate::search::fusion::assemble(
        &raw,
        candidates,
        &|id| index.lookup(id),
        &plan,
        total,
    ))
}

/// Model readiness and progress.
#[tauri::command]
pub fn get_model_status(state: S<'_>) -> ModelStatus {
    state.inference.status()
}

/// Model status without a Tauri `State`, for the integration test.
pub fn model_status_of(state: &Backend) -> ModelStatus {
    state.inference.status()
}

/// Download and verify the pinned model set.
///
/// Progress is observable through `get_model_status` while this runs, so the UI
/// can poll rather than needing a push channel.
#[tauri::command]
pub async fn prepare_models(state: S<'_>) -> Result<ModelStatus> {
    let inference = state.inference.clone();
    let joined = tauri::async_runtime::spawn_blocking(move || {
        inference.prepare(|_fraction, _message| {
            // The inference crate publishes live progress through status().
        })
    })
    .await;

    match joined {
        Ok(Ok(())) => {
            // Verify digests and load sessions before claiming readiness.
            state.inference.load()?;
            Ok(state.inference.status())
        }
        Ok(Err(e)) => Err(e),
        Err(e) => Err(HeftyError::new(
            ErrorKind::Internal,
            format!("Model preparation could not start: {e}"),
            "Check free disk space and network access, then retry.",
        )),
    }
}

/// Apply a partial settings patch and return the full authoritative state.
///
/// The renderer sends only the fields the user changed; omitted values are
/// preserved here rather than in the frontend. Unimplemented features are forced
/// off regardless of what the renderer sends.
#[tauri::command]
pub fn update_settings(state: S<'_>, settings: SettingsPatch) -> Result<AppState> {
    update_settings_impl(&state, settings)
}

/// Implementation behind `update_settings`.
pub fn update_settings_impl(state: &Backend, settings: SettingsPatch) -> Result<AppState> {
    state.update_settings(settings)?;
    state.app_state()
}

/// Quarantined records awaiting a rebuild.
#[tauri::command]
pub fn list_quarantine(state: S<'_>) -> Vec<String> {
    list_quarantine_impl(&state)
}

/// Implementation behind `list_quarantine`.
pub fn list_quarantine_impl(state: &Backend) -> Vec<String> {
    state
        .quarantine
        .lock()
        .expect("quarantine lock")
        .iter()
        .map(|q| q.record_id.clone())
        .collect()
}

/// Drop quarantined rows and re-index, so the affected files are re-extracted.
#[tauri::command]
pub fn rebuild_index(state: S<'_>) -> Result<AppState> {
    rebuild_index_impl(&state)
}

/// Implementation behind `rebuild_index`.
pub fn rebuild_index_impl(state: &Backend) -> Result<AppState> {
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
    start_scan(state)?;
    state.app_state()
}

/// Application state without a Tauri \`State\`.
pub fn app_state_of(state: &Backend) -> Result<AppState> {
    state.app_state()
}

// ---- helpers ------------------------------------------------------------

/// A decrypted record plus any per-file extraction warning.
type Record = StoredRecordLite;

/// Resolve an opaque result id to the indexed record it may act on.
///
/// A media search result carries `{recordId}#{ordinal}`, so an exact record-id
/// match alone made preview, open, reveal, copy-path and rename fail for every
/// media hit. This is the single place that understands both shapes, so each
/// action inherits the same validation instead of parsing the id itself.
///
/// Resolution is driven entirely by the encrypted store: the ordinal is looked
/// up as a row that belongs to the named record, so an id can never steer the
/// caller at a path the store did not put there. A malformed ordinal, an
/// out-of-range one, or one whose row is unreadable is NotFound, never a
/// fallthrough to some other record.
fn load_record(state: &Backend, id: &str) -> Result<Record> {
    let (records, _) = state.store.load_all()?;
    let not_found = || {
        HeftyError::new(
            ErrorKind::NotFound,
            "That result is no longer in the index",
            "Rescan the folder to refresh results.",
        )
        .with_detail(format!("id={id}"))
    };

    if let Some(r) = records.iter().find(|r| r.id == id) {
        return Ok(r.clone());
    }

    let Some((record_id, ordinal)) = split_occurrence_id(id) else {
        return Err(not_found());
    };
    // The occurrence must exist and must belong to the named record. This is the
    // trusted owner relationship; nothing in the id selects a path.
    if !store_owns_occurrence(state, &record_id, ordinal)? {
        return Err(not_found());
    }
    // And the record itself must still be indexed, not quarantined or missing.
    records
        .into_iter()
        .find(|r| r.id == record_id)
        .ok_or_else(not_found)
}

/// Split `{recordId}#{ordinal}` into its parts, rejecting anything malformed.
///
/// The ordinal must be a plain non-negative integer: no sign, no whitespace, no
/// separators, so `r#-1`, `r#../..`, `r#` and `r#1#2` are all refused.
fn split_occurrence_id(id: &str) -> Option<(String, u32)> {
    let (record_id, ordinal) = id.rsplit_once('#')?;
    if record_id.is_empty() || ordinal.is_empty() {
        return None;
    }
    if !ordinal.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Reject an ordinal too large for u32 rather than wrapping it.
    let ordinal: u32 = ordinal.parse().ok()?;
    Some((record_id.to_string(), ordinal))
}

/// Whether the store holds a readable occurrence row for this exact pair.
fn store_owns_occurrence(state: &Backend, record_id: &str, ordinal: u32) -> Result<bool> {
    let (occurrences, _problems) = state.store.load_occurrences()?;
    Ok(occurrences
        .iter()
        .any(|o| o.record_id == record_id && o.ordinal == ordinal))
}

/// The timestamp a result id addresses, when it addresses a timed occurrence.
fn occurrence_start(state: &Backend, id: &str) -> Option<f64> {
    let (record_id, ordinal) = split_occurrence_id(id)?;
    let (occurrences, _) = state.store.load_occurrences().ok()?;
    occurrences
        .iter()
        .find(|o| o.record_id == record_id && o.ordinal == ordinal)
        .map(|o| o.start_seconds)
}

fn resolve(state: &Backend, record: &Record) -> Result<PathBuf> {
    let roots = state.roots()?;
    actions::resolve_indexed(&record.secret.path, &roots)
}

/// A real creation date, or `None` when the record has no valid basis for one.
///
/// For audio and video, `timestamp_seconds` holds the media DURATION in seconds,
/// not a creation time. Formatting it as a date produced a 1970 timestamp for
/// every clip, so those kinds report no creation date rather than an invented
/// one. Documents and photos keep their existing behaviour.
fn created_at_for(record: &Record) -> Option<String> {
    if matches!(record.meta.kind, MediaKind::Audio | MediaKind::Video) {
        return None;
    }
    record.secret.timestamp_seconds.map(|t| iso8601(t as i64))
}

/// The cached transcript span of the occurrence this result id names.
///
/// Reuses the SAME parser the action resolver and the protocol use, so there is
/// no second ordinal grammar to drift. The occurrence rows are read from the
/// encrypted store; nothing here runs ASR, decodes a container, or opens a
/// media file. `None` means "this id names no cached span", which covers a bare
/// file id, a frame occurrence with no words, and an unreadable row.
fn occurrence_transcript(state: &Backend, result_id: &str) -> Option<String> {
    let (record_id, ordinal) = split_occurrence_id(result_id)?;
    let (occurrences, _) = state.store.load_occurrences().ok()?;
    let occ = occurrences
        .iter()
        .find(|o| o.record_id == record_id && o.ordinal == ordinal)?;
    let text = occ.secret.text.trim();
    // A frame occurrence legitimately carries no words; that is not an error.
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

/// The sealed frame JPEG for an occurrence, as a bounded data URL.
fn occurrence_thumbnail_data_url(state: &Backend, result_id: &str) -> Option<String> {
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine as _;
    let (record_id, ordinal) = split_occurrence_id(result_id)?;
    let (occurrences, _) = state.store.load_occurrences().ok()?;
    let occ = occurrences
        .iter()
        .find(|o| o.record_id == record_id && o.ordinal == ordinal)?;
    let bytes = occ.secret.thumbnail.as_ref()?;
    // Bound the payload again at read time. The bytes were bounded when sealed,
    // but this is the edge that reaches the renderer, so the ceiling is enforced
    // where it matters rather than trusted from storage.
    if bytes.is_empty() || bytes.len() > crate::extract::image::THUMB_MAX_BYTES {
        return None;
    }
    Some(format!("data:image/jpeg;base64,{}", B64.encode(bytes)))
}

/// The same occurrence-id parser the actions use, exposed so the media protocol
/// resolves an id through the identical rules instead of re-implementing them.
pub(crate) fn split_occurrence_id_for_protocol(id: &str) -> Option<(String, u32)> {
    split_occurrence_id(id)
}

/// Start the background scan the way the app does.
///
/// Exposed so an end-to-end test can drive the REAL production driver rather than
/// reimplementing it. The reconciliation of deleted files lives in the scan
/// itself, so only the real driver can prove it.
pub fn start_scan_for_test(state: &Backend) -> Result<()> {
    start_scan(state)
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
    // Gate embedding on engine readiness, not on the index already holding
    // vectors: a fresh library has none yet and must still get them.
    let with_vectors = state.inference_ready();

    let mut handles = Vec::new();
    for root in roots {
        handles.push(indexer::spawn_scan(
            state.store.clone(),
            state.inference.clone(),
            state.media.clone(),
            root,
            IndexOptions { with_vectors },
            indexer::ScanControl {
                progress: state.progress.clone(),
                cancel: Arc::new(AtomicBool::new(false)),
                // Never scan the app's own private directories, even when the
                // selected root contains them.
                exclude: state.private_roots(),
            },
        ));
    }
    // Join in the background so the command returns immediately.
    //
    // The scan thread itself has no AppState, so it cannot rebuild the in-memory
    // index. Without this publication the records it just wrote stayed invisible
    // to search until some unrelated command happened to refresh. Publishing here
    // is also what advances `corpusRevision`, so a scan that starts and finishes
    // between two renderer polls becomes observable even though the status is
    // unchanged.
    let (index_slot, revision, publication) = state.corpus_handles();
    let store = state.store.clone();
    let errors = state.background_errors();
    std::thread::spawn(move || {
        for h in handles {
            h.join();
        }
        // The SAME helper the foreground path uses. It takes the shared gate
        // before it reads the store, so a background publication cannot install
        // a corpus built before a concurrent foreground removal.
        match crate::state::publish_store_corpus(
            &store,
            &index_slot,
            &revision,
            &publication,
            crate::search::SearchIndex::build_with_media,
        ) {
            Ok(outcome) => {
                if !outcome.occ_problems.is_empty() {
                    errors
                        .lock()
                        .expect("errors lock")
                        .extend(outcome.occ_problems);
                }
            }
            Err(e) => {
                // Reported, and nothing is published, so the revision never claims
                // a corpus that was not installed.
                errors.lock().expect("errors lock").push(format!(
                    "Indexing finished, but the results could not be published: {}",
                    e.message
                ));
            }
        }
    });
    Ok(())
}

/// Synchronously index one selected folder. Used by the integration test and the
/// CLI smoke path so a test can assert on a finished scan.
pub fn index_folder_sync(state: &Backend, root: &Path) -> Result<usize> {
    let canonical = crate::paths::canonicalize(root)?;
    let id = crate::store::record_id(&canonical);
    state.store.add_folder(&id, &canonical)?;
    let opts = IndexOptions {
        // See start_scan: embedding is gated on engine readiness so a fresh
        // index can actually acquire its first vectors.
        with_vectors: state.inference_ready(),
    };
    // Same private-directory rule the watcher-driven scan uses, so a manual index
    // cannot read the encrypted index that lives under a selected root.
    let files = indexer::collect_files_excluding(&canonical, &state.private_roots())?;
    let mut indexed = 0usize;
    for f in &files {
        indexer::index_file(
            &state.store,
            &state.inference,
            &state.media,
            f,
            &canonical,
            &opts,
            &|| false,
        )?;
        indexed += 1;
    }
    state.refresh_index()?;
    Ok(indexed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::FixedKeyProvider;
    use crate::store::Store;
    use std::fs;

    /// Builds a backend against a scratch directory with an injected key, so
    /// neither the login keychain nor any user index is touched.
    fn build(dir: &tempfile::TempDir) -> Backend {
        let index = dir.path().join("index");
        Backend::open_for_test(index, dir.path().join("models"), 77).unwrap()
    }

    fn library(dir: &tempfile::TempDir) -> PathBuf {
        let lib = dir.path().join("library");
        fs::create_dir_all(&lib).unwrap();
        fs::write(
            lib.join("invoice-4471.txt"),
            "ACME invoice 4471 total 129.50",
        )
        .unwrap();
        fs::write(lib.join("notes.md"), "groceries milk bread coffee").unwrap();
        lib
    }

    #[test]
    fn search_returns_lexical_results_with_an_explicit_warning() {
        let dir = tempfile::tempdir().unwrap();
        let lib = library(&dir);
        let s = build(&dir);
        index_folder_sync(&s, &lib).unwrap();

        let plan = s.inference.plan_query("invoice", true);
        let resp = s.index.read().unwrap().search(
            &SearchQuery {
                query: "invoice".into(),
                ..Default::default()
            },
            &plan,
        );
        assert_eq!(resp.results.len(), 1);
        assert!(
            !resp.semantic_ready,
            "no models present, so semantic must be false"
        );
        assert!(!resp.warnings.is_empty(), "a missing model must be stated");
    }

    #[test]
    fn unknown_result_id_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let s = build(&dir);
        let err = load_record(&s, "does-not-exist").unwrap_err();
        assert_eq!(err.kind, ErrorKind::NotFound);
        assert!(err.action.contains("Rescan"));
    }

    #[test]
    fn remove_folder_leaves_originals_intact() {
        let dir = tempfile::tempdir().unwrap();
        let lib = library(&dir);
        let f = lib.join("notes.md");
        let before = fs::read(&f).unwrap();
        let s = build(&dir);
        index_folder_sync(&s, &lib).unwrap();
        let folder_id = s.folder_summaries().unwrap()[0].id.clone();
        s.store.remove_folder(&folder_id).unwrap();
        s.refresh_index().unwrap();
        assert_eq!(
            fs::read(&f).unwrap(),
            before,
            "originals must survive index removal"
        );
        assert!(s.folder_summaries().unwrap().is_empty());
    }

    #[test]
    fn rename_through_the_command_updates_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let lib = library(&dir);
        let s = build(&dir);
        index_folder_sync(&s, &lib).unwrap();

        let record = load_record(&s, &record_id_named(&s, "notes.md")).unwrap();
        let new_path = actions::rename(
            &actions::resolve_indexed(&record.secret.path, &s.roots().unwrap()).unwrap(),
            "journal.md",
            &lib,
        )
        .unwrap();
        s.store.delete_record(&record.id).unwrap();
        indexer::index_file(
            &s.store,
            &s.inference,
            &s.media,
            &new_path,
            &lib,
            &IndexOptions {
                with_vectors: false,
                // A temp fixture has no app-private
            },
            &|| false,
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
        assert!(names.contains(&"journal.md".to_string()));
        assert!(!names.contains(&"notes.md".to_string()));
    }

    fn record_id_named(s: &Backend, name: &str) -> String {
        s.store
            .load_all()
            .unwrap()
            .0
            .into_iter()
            .find(|r| r.secret.name == name)
            .map(|r| r.id)
            .expect("record exists")
    }

    #[test]
    fn preview_text_is_bounded_and_flagged_partial() {
        let dir = tempfile::tempdir().unwrap();
        let lib = library(&dir);
        fs::write(lib.join("big.txt"), "word ".repeat(20_000)).unwrap();
        let s = build(&dir);
        index_folder_sync(&s, &lib).unwrap();

        let id = record_id_named(&s, "big.txt");
        let p = get_preview_impl(&s, id).unwrap();
        assert_eq!(p.text_kind, Some(PreviewTextKind::Partial));
        assert_eq!(p.truncated, Some(true));
        assert!(p.text.unwrap().chars().count() <= crate::search::PREVIEW_TEXT_LIMIT);
    }

    #[test]
    fn preview_carries_mime_size_and_modified_time() {
        let dir = tempfile::tempdir().unwrap();
        let lib = library(&dir);
        let s = build(&dir);
        index_folder_sync(&s, &lib).unwrap();
        let p = get_preview_impl(&s, record_id_named(&s, "notes.md")).unwrap();
        assert_eq!(p.mime_type.as_deref(), Some("text/markdown"));
        assert!(p.size_bytes.unwrap() > 0);
        assert!(p.modified_at.unwrap().ends_with('Z'));
        assert_eq!(p.text_kind, Some(PreviewTextKind::Text));
    }

    #[test]
    fn quarantine_listing_is_empty_for_a_healthy_index() {
        let dir = tempfile::tempdir().unwrap();
        let s = build(&dir);
        assert!(list_quarantine_impl(&s).is_empty());
    }

    #[test]
    fn image_search_without_models_reports_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let lib = library(&dir);
        // A real, decodable PNG so the failure under test is the missing model,
        // not a bad input file.
        let img = lib.join("photo.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([10, 20, 30]))
            .save(&img)
            .unwrap();
        let s = build(&dir);
        index_folder_sync(&s, &lib).unwrap();

        let r = image_search_impl(
            &s,
            ImageSearchQuery {
                image_path: Some(img.to_string_lossy().into_owned()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            !r.semantic_ready,
            "without models the backend must not claim readiness"
        );
        assert!(r.results.is_empty());
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("Models are not ready")),
            "the missing model must be stated: {:?}",
            r.warnings
        );
    }

    #[test]
    fn image_search_rejects_a_non_image_input_as_a_caller_error() {
        let dir = tempfile::tempdir().unwrap();
        let lib = library(&dir);
        let s = build(&dir);
        index_folder_sync(&s, &lib).unwrap();
        // A markdown file is not an image. That is a caller error and stays
        // visible, rather than being folded into a missing-model message.
        let err = image_search_impl(
            &s,
            ImageSearchQuery {
                image_path: Some(lib.join("notes.md").to_string_lossy().into_owned()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Extraction);
    }

    #[test]
    fn image_search_reports_screen_capture_as_unimplemented() {
        let dir = tempfile::tempdir().unwrap();
        let s = build(&dir);
        let r = image_search_impl(
            &s,
            ImageSearchQuery {
                screen_capture: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!r.semantic_ready);
        assert!(r.warnings[0].contains("not implemented"));
    }

    #[test]
    fn image_search_requires_an_image_path() {
        let dir = tempfile::tempdir().unwrap();
        let s = build(&dir);
        assert_eq!(
            image_search_impl(&s, ImageSearchQuery::default())
                .unwrap_err()
                .kind,
            ErrorKind::InvalidArgument
        );
    }

    #[test]
    fn store_is_shared_across_threads_safely() {
        // The indexing worker runs on its own thread, so the store must be Sync.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Store>();
        assert_send_sync::<FixedKeyProvider>();
    }
}
