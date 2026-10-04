//! Application state shared by every Tauri command.
//!
//! Holds the durable store, the in-memory search index, the inference bridge,
//! settings and indexing progress. Commands take `State<AppState>` and mutate
//! through interior mutability guarded by mutexes.

use crate::error::{ErrorKind, ErrorKindMessage, HeftyError, Result};
use crate::indexer::Progress;
use crate::inference_bridge::InferenceBridge;
// The wire type and the backend struct share a name, so the wire type is
// imported under an explicit alias rather than shadowed.
use crate::model::{
    AppState as WireAppState, FolderSummary, IndexingState, Settings, SettingsPatch,
};
use crate::search::SearchIndex;
use crate::store::{QuarantineEntry, Store};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Persisted, non-sensitive preferences. Kept in a small JSON file next to the
/// index; deliberately not encrypted because it holds no user content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SettingsFile {
    settings: Settings,
}

/// Install a freshly built corpus and advance the publication generation.
///
/// Both happen under the single index write lock, which is what prevents a
/// reader from observing a new revision while still searching the previous
/// snapshot. The index is built by the caller BEFORE this is called, so no lock
/// is held across the build and no database mutex is held here.
fn publish_corpus(index: &RwLock<SearchIndex>, revision: &AtomicU64, built: SearchIndex) {
    let mut slot = index.write().expect("index write lock");
    *slot = built;
    revision.fetch_add(1, Ordering::SeqCst);
}

/// Publish a corpus built by the background scan thread.
pub(crate) fn publish_built_corpus(
    index: &RwLock<SearchIndex>,
    revision: &AtomicU64,
    built: SearchIndex,
) {
    publish_corpus(index, revision, built);
}

pub struct AppState {
    pub store: Arc<Store>,
    /// Shared so the background scan thread can publish a finished corpus without
    /// holding a handle to the whole `AppState`. `Arc` derefs, so existing
    /// `state.index.read()` callers are unchanged.
    pub index: Arc<RwLock<SearchIndex>>,
    pub inference: Arc<InferenceBridge>,
    pub progress: Arc<Progress>,
    pub settings: Mutex<Settings>,
    /// Quarantined rows awaiting a rebuild action.
    pub quarantine: Mutex<Vec<QuarantineEntry>>,
    /// User-facing error lines. Plain strings, because that is what the UI
    /// renders; each line already carries its remediation.
    pub errors: Mutex<Vec<String>>,
    settings_path: PathBuf,
    /// Active scan, if any.
    pub scan: Mutex<Option<crate::indexer::ScanHandle>>,
    /// Root used for the on-disk CLI smoke test and for previews.
    pub model_root: PathBuf,
    /// Bounded local media extraction: speech and frame sampling.
    pub media: Arc<crate::media::MediaBridge>,
    /// Monotonic corpus publication generation. See
    /// [`crate::model::AppState::corpus_revision`]: process-lifetime, bumped
    /// only when a real index is published.
    corpus_revision: Arc<AtomicU64>,
    /// Sink for messages raised on background threads, drained into `errors` by
    /// `app_state`. Separate from the public `errors` field so that field keeps
    /// its existing type.
    background_errors: Arc<Mutex<Vec<String>>>,
}

impl AppState {
    /// The shared publication handles, cloned by the background scan thread so it
    /// can publish a finished corpus without a handle to the whole AppState.
    pub(crate) fn corpus_handles(&self) -> (Arc<RwLock<SearchIndex>>, Arc<AtomicU64>) {
        (self.index.clone(), self.corpus_revision.clone())
    }

    /// The shared error sink for background publication.
    pub(crate) fn background_errors(&self) -> Arc<Mutex<Vec<String>>> {
        self.background_errors.clone()
    }

    /// Open the store, rebuild the in-memory index, and recover any
    /// interrupted indexing work.
    pub fn open(index_dir: PathBuf, model_root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&index_dir).map_err(|e| {
            HeftyError::new(
                ErrorKind::Io,
                format!("Could not create the index folder: {}", e.kind_message()),
                "Check that the location is writable, then restart Hefty Search.",
            )
            .with_path(&index_dir)
        })?;
        let key_provider = crate::crypto::OsKeychainProvider::new(&index_dir);
        let store = Arc::new(Store::open(&index_dir.join("index.sqlite"), &key_provider)?);
        let (records, quarantine) = store.load_all()?;
        let (occurrences, _occ_problems) = store.load_occurrences()?;

        let state = Self {
            index: Arc::new(RwLock::new(SearchIndex::build_with_media(
                &records,
                &occurrences,
            ))),
            inference: Arc::new(InferenceBridge::new(model_root.clone())),
            progress: Arc::new(Progress::default()),
            settings: Mutex::new(Settings::default()),
            quarantine: Mutex::new(quarantine),
            errors: Mutex::new(Vec::new()),
            settings_path: index_dir.join("settings.json"),
            scan: Mutex::new(None),
            model_root: model_root.clone(),
            store,
            media: Arc::new(crate::media::MediaBridge::new(
                &model_root,
                &index_dir.join("scratch"),
            )),
            // Opening builds and installs an index from a successful sealed store
            // load, and that IS a publication, so the first observable revision
            // is 1. A failed load returns Err before this point and therefore
            // never publishes.
            corpus_revision: Arc::new(AtomicU64::new(1)),
            background_errors: Arc::new(Mutex::new(Vec::new())),
        };

        state.load_settings()?;
        state.recover()?;
        Ok(state)
    }

    /// Test/preview construction with an injected key, never touching the user
    /// keychain or the real index.
    ///
    /// Behaves exactly like [`AppState::open`] apart from the key source, so a
    /// test exercises the same settings load and recovery path as the app.
    pub fn open_for_test(index_dir: PathBuf, model_root: PathBuf, seed: u8) -> Result<Self> {
        std::fs::create_dir_all(&index_dir).ok();
        let key_provider = crate::crypto::FixedKeyProvider::new(seed);
        let store = Arc::new(Store::open(&index_dir.join("index.sqlite"), &key_provider)?);
        let (records, quarantine) = store.load_all()?;
        let (occurrences, _occ_problems) = store.load_occurrences()?;
        let state = Self {
            index: Arc::new(RwLock::new(SearchIndex::build_with_media(
                &records,
                &occurrences,
            ))),
            inference: Arc::new(InferenceBridge::new(model_root.clone())),
            progress: Arc::new(Progress::default()),
            settings: Mutex::new(Settings::default()),
            quarantine: Mutex::new(quarantine),
            errors: Mutex::new(Vec::new()),
            settings_path: index_dir.join("settings.json"),
            scan: Mutex::new(None),
            media: Arc::new(crate::media::MediaBridge::new(
                &model_root,
                &index_dir.join("scratch"),
            )),
            model_root,
            store,
            // Opening builds and installs an index from a successful sealed
            // store load, and that IS a publication, so the first observable
            // revision is 1. A failed load returns Err before this point and
            // therefore never publishes.
            corpus_revision: Arc::new(AtomicU64::new(1)),
            background_errors: Arc::new(Mutex::new(Vec::new())),
        };
        state.load_settings()?;
        state.recover()?;
        Ok(state)
    }

    /// Rescan the durable store and rebuild the in-memory index.
    pub fn refresh_index(&self) -> Result<usize> {
        let (records, quarantine) = self.store.load_all()?;
        let (occurrences, occ_problems) = self.store.load_occurrences()?;
        let n = records
            .iter()
            .filter(|r| r.meta.state == crate::store::RecordState::Indexed)
            .count();
        // Build outside the lock, then publish both the index and the revision
        // under the single write lock. Doing the two together is what prevents a
        // reader from seeing a new revision while still searching the old
        // snapshot. The store lock is NOT held across the build: `load_all`
        // above already released it, so no database mutex is held here.
        publish_corpus(
            &self.index,
            &self.corpus_revision,
            SearchIndex::build_with_media(&records, &occurrences),
        );
        *self.quarantine.lock().expect("quarantine lock") = quarantine;
        // A corrupt occurrence is reported without taking the record down.
        if !occ_problems.is_empty() {
            let mut errors = self.errors.lock().expect("errors lock");
            errors.extend(occ_problems);
        }
        Ok(n)
    }

    /// Return any in-flight jobs to the pending queue so indexing resumes
    /// rather than restarting. Called on startup.
    fn recover(&self) -> Result<()> {
        let n = self.store.requeue_inflight()?;
        if n > 0 {
            self.errors.lock().expect("errors lock").push(format!(
                "Recovered {n} interrupted indexing job(s) from a previous session; indexing continues automatically."
            ));
        }
        Ok(())
    }

    // ---- settings -------------------------------------------------------

    fn load_settings(&self) -> Result<()> {
        if !self.settings_path.exists() {
            return Ok(());
        }
        let raw = std::fs::read_to_string(&self.settings_path)
            .map_err(|e| HeftyError::io("Could not read settings", &self.settings_path, &e))?;
        match serde_json::from_str::<SettingsFile>(&raw) {
            Ok(sf) => {
                // People search is not implemented; force it off regardless of
                // what is on disk so the UI cannot show a fake enabled toggle.
                let mut settings = sf.settings;
                settings.people_enabled = false;
                settings.people_supported = false;
                *self.settings.lock().expect("settings lock") = settings;
            }
            Err(_) => {
                // A corrupt settings file must not brick the app.
                self.errors.lock().expect("errors lock").push(format!(
                    "{}: settings could not be read, so defaults were used; the file will be overwritten on the next change.",
                    self.settings_path.display()
                ));
            }
        }
        Ok(())
    }

    /// Apply a partial settings patch and persist the result.
    ///
    /// Ordering is deliberate and atomic: the whole read-modify-write runs under the
    /// settings lock, and the file is written BEFORE the in-memory value is
    /// published. If the write fails, memory still holds the previous valid
    /// settings rather than a half-applied change, so a disk failure can never leave
    /// memory and disk disagreeing.
    ///
    /// Returns the full settings that were stored.
    pub fn update_settings(&self, patch: SettingsPatch) -> Result<Settings> {
        let mut guard = self.settings.lock().expect("settings lock");
        // Merge under the lock so two concurrent patches cannot read the same
        // base and lose one side.
        let mut sanitized = patch.apply(&guard);
        // Unimplemented features cannot be turned on from the UI, and the UI is
        // told so explicitly rather than being left to infer it.
        sanitized.people_enabled = false;
        sanitized.people_supported = false;
        // Bound the page size so a hostile value cannot blow up the UI.
        sanitized.results_per_group = sanitized.results_per_group.clamp(1, 500);
        let body = serde_json::to_string_pretty(&SettingsFile {
            settings: sanitized.clone(),
        })
        .map_err(|e| {
            HeftyError::new(
                ErrorKind::Internal,
                "Could not encode settings",
                "Report this as a bug.",
            )
            .with_detail(e.to_string())
        })?;
        // Publish only after the durable write succeeds.
        std::fs::write(&self.settings_path, body)
            .map_err(|e| HeftyError::io("Could not save settings", &self.settings_path, &e))?;
        *guard = sanitized.clone();
        Ok(sanitized)
    }

    // ---- folders --------------------------------------------------------

    pub fn folder_summaries(&self) -> Result<Vec<FolderSummary>> {
        let folders = self.store.folders()?;
        let mut out = Vec::with_capacity(folders.len());
        for (id, path) in folders {
            let count = self.store.folder_record_count(&id)?;
            out.push(FolderSummary {
                id,
                path: path.to_string_lossy().into_owned(),
                file_count: count,
                // A folder is ready once recorded; run progress lives in
                // AppState.indexing rather than being duplicated per folder.
                status: "ready".to_string(),
                last_error: None,
            });
        }
        Ok(out)
    }

    /// The folders the user has explicitly selected. All path resolution is
    /// bounded by this list.
    pub fn roots(&self) -> Result<Vec<PathBuf>> {
        Ok(self.store.folders()?.into_iter().map(|(_, p)| p).collect())
    }

    // ---- assembled state -------------------------------------------------

    /// Summaries for every stored folder. Rows that fail decryption become an
    /// "unavailable" summary carrying the reason rather than an empty list.
    fn folder_summaries_reporting(&self, errors: &mut Vec<String>) -> Result<Vec<FolderSummary>> {
        let (folders, failed) = self.store.folders_reporting()?;
        errors.extend(failed);
        let mut out = Vec::with_capacity(folders.len());
        for (id, path) in folders {
            let count = self.store.folder_record_count(&id)?;
            out.push(FolderSummary {
                id,
                path: path.to_string_lossy().into_owned(),
                file_count: count,
                // A folder is ready once recorded; run progress lives in
                // AppState.indexing rather than being duplicated per folder.
                status: "ready".to_string(),
                last_error: None,
            });
        }
        Ok(out)
    }

    pub fn app_state(&self) -> Result<WireAppState> {
        let indexing: IndexingState = self.progress.snapshot();
        let mut errors = self.errors.lock().expect("errors lock").clone();
        errors.extend(indexing.errors.iter().cloned());
        // Surface quarantined rows so corruption is never invisible.
        let quarantine = self.quarantine.lock().expect("quarantine lock");
        for q in quarantine.iter() {
            errors.push(format!(
                "Record {} failed its integrity check: {}. Run Rebuild index to re-extract it.",
                q.record_id, q.reason
            ));
        }
        drop(quarantine);

        // A folder row that cannot be decrypted is corruption, not a fatal error: the
        // UI must still render so the user can act on the message.
        // Surface anything a background publication raised.
        let bg = std::mem::take(
            &mut *self
                .background_errors
                .lock()
                .expect("background errors lock"),
        );
        errors.extend(bg);

        let mut folder_errors = Vec::new();
        let folders = self.folder_summaries_reporting(&mut folder_errors)?;
        errors.extend(folder_errors);

        let models = self.inference.status();
        Ok(WireAppState {
            folders,
            indexing,
            models: models.clone(),
            settings: self.settings.lock().expect("settings lock").clone(),
            errors,
            // Read after the publication lock above, so the value always
            // describes an index that is already installed.
            corpus_revision: self.corpus_revision.load(Ordering::SeqCst),
        })
    }

    /// Whether the engine can produce vectors right now.
    ///
    /// This is the gate for *writing* vectors during indexing. It deliberately
    /// does not consult the index: on a fresh library `has_visual_vectors` is
    /// false, so gating on it would mean the first scan never embeds anything
    /// and semantic search could never bootstrap.
    pub fn inference_ready(&self) -> bool {
        self.inference.status().ready
    }

    /// Whether semantic retrieval is currently usable end to end.
    pub fn semantic_ready(&self) -> bool {
        self.inference_ready() && self.index.read().expect("index read").has_visual_vectors()
    }

    pub fn current_scan_running(&self) -> bool {
        self.scan
            .lock()
            .expect("scan lock")
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let s = AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 42)
            .unwrap();
        (dir, s)
    }

    #[test]
    fn opens_with_an_empty_index() {
        let (_d, s) = state();
        assert_eq!(s.app_state().unwrap().folders.len(), 0);
        assert!(!s.semantic_ready());
    }

    #[test]
    fn people_search_cannot_be_enabled_through_settings() {
        let (_d, s) = state();
        let patch = SettingsPatch {
            people_enabled: Some(true),
            people_supported: Some(true),
            ..Default::default()
        };
        s.update_settings(patch).unwrap();
        let out = s.app_state().unwrap().settings;
        assert!(!out.people_enabled, "unimplemented feature must stay off");
        assert!(!out.people_supported);
    }

    #[test]
    fn settings_persist_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index");
        {
            let s = AppState::open_for_test(index.clone(), dir.path().join("models"), 42).unwrap();
            let patch = SettingsPatch {
                reduced_motion: Some(true),
                theme: Some(crate::model::ThemeMode::Dark),
                ..Default::default()
            };
            s.update_settings(patch).unwrap();
        }
        let s2 = AppState::open_for_test(index, dir.path().join("models"), 42).unwrap();
        let out = s2.app_state().unwrap().settings;
        assert!(out.reduced_motion);
        assert_eq!(out.theme, crate::model::ThemeMode::Dark);
    }

    #[test]
    fn corrupt_settings_fall_back_to_defaults_with_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index");
        std::fs::create_dir_all(&index).unwrap();
        std::fs::write(index.join("settings.json"), "{ not json").unwrap();
        let s = AppState::open_for_test(index, dir.path().join("models"), 42).unwrap();
        let st = s.app_state().unwrap();
        assert_eq!(st.settings, Settings::default());
        assert!(st.errors.iter().any(|e| e.contains("settings")));
    }

    #[test]
    fn add_and_remove_folder_updates_state() {
        let (_d, s) = state();
        let lib = _d.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        s.store.add_folder("f1", &lib).unwrap();
        let st = s.app_state().unwrap();
        assert_eq!(st.folders.len(), 1);
        assert_eq!(st.folders[0].file_count, 0);

        assert_eq!(s.store.remove_folder("f1").unwrap(), 0);
        assert_eq!(s.app_state().unwrap().folders.len(), 0);
    }

    #[test]
    fn recovery_reports_interrupted_jobs() {
        let (_d, s) = state();
        s.store
            .enqueue("j1", std::path::Path::new("/x/a.txt"), "f1")
            .unwrap();
        s.store.claim_job().unwrap().unwrap();
        // A fresh open over the same directory simulates a restart.
        let index_dir = s.settings_path.parent().unwrap().to_path_buf();
        let s2 = AppState::open_for_test(index_dir, _d.path().join("models"), 42).unwrap();
        assert!(s2
            .app_state()
            .unwrap()
            .errors
            .iter()
            .any(|e| e.contains("Recovered 1")));
        assert_eq!(
            s2.store.pending_job_count().unwrap(),
            1,
            "the job must resume, not vanish"
        );
    }

    #[test]
    fn indexing_status_is_idle_before_any_scan() {
        let (_d, s) = state();
        assert_eq!(
            s.app_state().unwrap().indexing.status,
            crate::model::IndexingStatus::Idle
        );
    }
}
