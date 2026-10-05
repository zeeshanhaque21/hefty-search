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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Persisted, non-sensitive preferences. Kept in a small JSON file next to the
/// index; deliberately not encrypted because it holds no user content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SettingsFile {
    settings: Settings,
}

/// What a publication observed, returned to the caller for bookkeeping.
pub(crate) struct PublishOutcome {
    /// Live (non-missing) records in the snapshot that was published.
    pub n_records: usize,
    /// Records quarantined by the load that was just published.
    pub quarantine: Vec<crate::store::QuarantineEntry>,
    /// Occurrence rows that failed their integrity check in that load.
    pub occ_problems: Vec<String>,
}

/// The ONE store-snapshot / build / publish pipeline.
///
/// Every publication path goes through here: `refresh_index` in the foreground
/// and the background scan completion. It acquires the shared publication gate
/// BEFORE it reads the store, which is what makes ordering correct. Gating only
/// at install time was not enough: both paths used to snapshot and build first,
/// so an older pre-built corpus could be installed after a newer one, pairing a
/// fresh revision with stale contents.
///
/// Ordering guarantees:
/// - The gate is never taken while a SQL connection or transaction is open;
///   `load_all` releases the store lock before anything is built.
/// - The gate is held across the build, so a waiting publisher reads the store
///   only after this one installed.
/// - The index write lock is still taken only for the install itself, so queries
///   keep reading the previous corpus while the new one is built.
///
/// `build` exists so a regression test can halt at the exact pre-install
/// boundary. Production always passes `SearchIndex::build_with_media`.
pub(crate) fn publish_store_corpus(
    store: &Store,
    index: &RwLock<SearchIndex>,
    revision: &AtomicU64,
    publication: &Mutex<()>,
    build: impl FnOnce(&[crate::store::LoadedRecord], &[crate::store::LoadedOccurrence]) -> SearchIndex,
) -> Result<PublishOutcome> {
    // BEFORE any store read. This ordering is the whole fix.
    let _gate = publication.lock().expect("publication lock");

    let (records, quarantine) = store.load_all()?;
    let (occurrences, occ_problems) = store.load_occurrences()?;
    let n_records = records
        .iter()
        .filter(|r| r.meta.state == crate::store::RecordState::Indexed)
        .count();

    // No store lock is held here: `load_all` returned owned data.
    let built = build(&records, &occurrences);
    publish_corpus(index, revision, built);

    Ok(PublishOutcome {
        n_records,
        quarantine,
        occ_problems,
    })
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
    /// renders; each line already carries its remediation. Shared so a background
    /// component can report without owning the whole `AppState`.
    pub errors: Arc<Mutex<Vec<String>>>,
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
    /// Serialises the WHOLE snapshot-load-build-install pipeline.
    ///
    /// Taking only the index write lock at install time was not enough: both
    /// publication paths snapshot the store and build a corpus BEFORE installing,
    /// so an older pre-built corpus could be installed after a newer one and
    /// leave a fresh revision paired with stale contents. Holding this gate across
    /// load, build and install makes a later publication load the store AFTER the
    /// earlier one installed, so it can only end up fresher.
    ///
    /// It is deliberately NOT the search read lock: a query keeps reading the
    /// previous corpus until the new one is fully built. Callers mutate the store
    /// and release the connection BEFORE taking this gate, so no SQL connection
    /// or transaction is ever held across it and the two locks cannot deadlock.
    publication: Arc<Mutex<()>>,
}

/// The shared handles a background component needs to index and publish.
///
/// This exists so a component such as the filesystem watcher can do real work
/// without holding the whole `AppState`. It is Clone and consists only of `Arc`
/// fields, so the watcher and `AppState` refer to the SAME state without either
/// owning the other. There is no reference cycle to keep `AppState` alive.
#[derive(Clone)]
pub struct ScanContext {
    pub store: Arc<Store>,
    pub index: Arc<RwLock<SearchIndex>>,
    pub revision: Arc<AtomicU64>,
    pub publication: Arc<Mutex<()>>,
    pub inference: Arc<InferenceBridge>,
    pub media: Arc<crate::media::MediaBridge>,
    pub errors: Arc<Mutex<Vec<String>>>,
    /// Whether semantic retrieval is usable, captured per scan.
    pub with_vectors: bool,
    /// This application's own private directories, by exact path.
    ///
    /// These hold the encrypted index, the model cache and scratch output. If a
    /// user selects an ANCESTOR of them they must be neither scanned nor
    /// watched, or the backend would index its own database and then react to
    /// its own writes. Exact paths, not name patterns: a user folder that merely
    /// happens to be called "index" is ordinary content and stays indexed.
    pub private_roots: Arc<Vec<std::path::PathBuf>>,
    /// The scan currently running in the background, published before it starts.
    ///
    /// This is production observability, not a test hook: it is what makes a
    /// watcher-driven scan visible through the same `IndexingState` the indexing
    /// status command already reports. A caller can observe real progress and
    /// whether it was cancelled.
    pub scan_progress: Arc<Mutex<Option<Arc<crate::indexer::Progress>>>>,
    /// One cancellation flag per watched root.
    ///
    /// It lives here rather than on the watcher controller because BOTH the
    /// controller (which revokes a watch) and the worker thread (which runs the
    /// scan) need it, and the worker is a free function that only carries a
    /// `ScanContext`. A revocation sets the flag, and `run_scan` already
    /// rechecks it every 64 files.
    pub cancels: Arc<Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>>,
}

impl ScanContext {
    /// The cancellation flag for a root, created on demand.
    ///
    /// Created before any scan starts for that root, so a scan always reads a
    /// flag a revocation can actually set.
    #[must_use]
    pub fn cancel_flag(&self, folder_id: &str) -> Arc<AtomicBool> {
        self.cancels
            .lock()
            .expect("cancels lock")
            .entry(folder_id.to_string())
            .or_insert_with(|| Arc::new(AtomicBool::new(false)))
            .clone()
    }

    /// Cancel an in-flight rescan for a root and forget its flag.
    ///
    /// Safe for an unknown id.
    pub fn cancel_root(&self, folder_id: &str) {
        if let Some(flag) = self.cancels.lock().expect("cancels lock").remove(folder_id) {
            // Signal while the entry still exists, so a scan cannot be holding a
            // flag that a revocation is about to drop.
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Whether a folder id is currently a registered selection.
    ///
    /// Read from the authoritative store every time, so a stale in-memory grant
    /// can never survive a removal.
    #[must_use]
    pub fn is_authorized(&self, folder_id: &str) -> bool {
        self.store
            .folders()
            .map(|f| f.iter().any(|(id, _)| id == folder_id))
            .unwrap_or(false)
    }
}

impl ScanContext {
    /// Rescan ONE already-authorized root synchronously, then publish.
    ///
    /// This is the seam the filesystem watcher drives. It reuses the existing
    /// `run_scan` worker and the same shared publication pipeline, so there is no
    /// second extractor, no second publisher and no duplicated scanning logic.
    /// `run_scan` reconciles deletions for this root only, because
    /// `mark_missing_in_folder` is scoped to it.
    pub fn scan_root_and_publish(&self, root: &std::path::Path) -> Result<usize> {
        let flag = Arc::new(AtomicBool::new(false));
        self.scan_root_and_publish_cancellable(root, &flag)
    }

    /// The same rescan, but abortable.
    ///
    /// `cancel` is observed by the existing `run_scan` loop, which already
    /// rechecks it every 64 files and skips the deletion reconcile when set. A
    /// cancelled run publishes NOTHING, so a scan interrupted by a folder
    /// revocation can never install a half-finished corpus.
    pub fn scan_root_and_publish_cancellable(
        &self,
        root: &std::path::Path,
        cancel: &Arc<AtomicBool>,
    ) -> Result<usize> {
        // Canonicalise before anything reads content, so an event naming a
        // symlinked spelling still scans the one real root.
        let canonical = crate::paths::canonicalize(root)?;

        let progress = Arc::new(crate::indexer::Progress::default());
        // Publish the handle BEFORE the run so a caller can observe real progress
        // rather than infer that work started.
        *self.scan_progress.lock().expect("scan progress lock") = Some(progress.clone());

        crate::indexer::run_scan(
            &self.store,
            &self.inference,
            &self.media,
            &canonical,
            &crate::indexer::IndexOptions {
                with_vectors: self.with_vectors,
            },
            &crate::indexer::ScanControl {
                progress,
                // The caller's own flag, shared rather than copied, so a
                // revocation sets the very flag `run_scan` polls.
                cancel: cancel.clone(),
                // Never read our own private directories, even when the selected
                // root contains them.
                exclude: (*self.private_roots).clone(),
            },
        );

        // A cancelled run must not publish. The store may hold rows written
        // before the cancellation, and installing them would be a stale
        // publication for a root the user may already have handed back.
        let cancelled = cancel.load(Ordering::SeqCst);
        *self.scan_progress.lock().expect("scan progress lock") = None;
        if cancelled {
            return Ok(0);
        }
        // Publish through the SAME helper the foreground and background paths
        // use, so watcher-driven publication has identical ordering guarantees.
        let outcome = publish_store_corpus(
            &self.store,
            &self.index,
            &self.revision,
            &self.publication,
            crate::search::SearchIndex::build_with_media,
        )?;
        if !outcome.occ_problems.is_empty() {
            self.errors
                .lock()
                .expect("errors lock")
                .extend(outcome.occ_problems);
        }
        Ok(outcome.n_records)
    }
}

impl AppState {
    /// The shared publication handles, cloned by the background scan thread so it
    /// can publish a finished corpus without a handle to the whole AppState.
    pub(crate) fn corpus_handles(
        &self,
    ) -> (Arc<RwLock<SearchIndex>>, Arc<AtomicU64>, Arc<Mutex<()>>) {
        (
            self.index.clone(),
            self.corpus_revision.clone(),
            self.publication.clone(),
        )
    }

    /// The shared error sink for background publication.
    pub(crate) fn background_errors(&self) -> Arc<Mutex<Vec<String>>> {
        self.background_errors.clone()
    }

    /// This application's own private directories, by exact canonical path.
    ///
    /// Derived from where the store and the model cache actually live, not from
    /// a name pattern, so a user directory that happens to share a name is
    /// unaffected.
    #[must_use]
    pub fn private_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        // `settings_path` is `<index_dir>/settings.json`, so its parent is the
        // index directory in both the production and test constructors.
        if let Some(index_dir) = self.settings_path.parent() {
            roots.push(index_dir.to_path_buf());
            roots.push(index_dir.join("scratch"));
        }
        roots.push(self.model_root.clone());
        roots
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
            errors: Arc::new(Mutex::new(Vec::new())),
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
            publication: Arc::new(Mutex::new(())),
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
            errors: Arc::new(Mutex::new(Vec::new())),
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
            publication: Arc::new(Mutex::new(())),
        };
        state.load_settings()?;
        state.recover()?;
        Ok(state)
    }

    /// Rescan the durable store and rebuild the in-memory index.
    pub fn refresh_index(&self) -> Result<usize> {
        // Every store mutation a caller makes happens before it calls this, and
        // the store connection is released inside the helper, so this never
        // nests inside a DB transaction.
        let outcome = publish_store_corpus(
            &self.store,
            &self.index,
            &self.corpus_revision,
            &self.publication,
            SearchIndex::build_with_media,
        )?;
        *self.quarantine.lock().expect("quarantine lock") = outcome.quarantine;
        // A corrupt occurrence is reported without taking the record down.
        if !outcome.occ_problems.is_empty() {
            let mut errors = self.errors.lock().expect("errors lock");
            errors.extend(outcome.occ_problems);
        }
        Ok(outcome.n_records)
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

    /// The shared handles a background component needs.
    #[must_use]
    pub fn scan_context(&self) -> ScanContext {
        ScanContext {
            store: self.store.clone(),
            index: self.index.clone(),
            revision: self.corpus_revision.clone(),
            publication: self.publication.clone(),
            inference: self.inference.clone(),
            media: self.media.clone(),
            errors: self.errors.clone(),
            with_vectors: self.inference_ready(),
            private_roots: Arc::new(self.private_roots()),
            scan_progress: Arc::new(Mutex::new(None)),
            cancels: Arc::new(Mutex::new(std::collections::HashMap::new())),
        }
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
    use std::time::Duration;

    fn state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let s = AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 42)
            .unwrap();
        (dir, s)
    }

    /// FALSIFIER for the publication-ordering hypothesis, driven through the
    /// REAL production pipeline.
    ///
    /// It calls `publish_store_corpus`, the same helper both `refresh_index` and
    /// the background scan completion use, with a builder that halts at the exact
    /// pre-install boundary. It does NOT re-implement the gate locally: if the
    /// production acquisition inside that helper were removed, this test would
    /// fail, which is the property the previous version of it lacked.
    ///
    /// Deterministic: a real store, real records, a real deletion, channels with
    /// bounded timeouts. No sleeps, no busy-wait, no timing assumptions.
    #[test]
    fn the_production_pipeline_blocks_a_second_publisher_before_it_reads_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = std::sync::Arc::new(
            Store::open(
                &dir.path().join("index.sqlite"),
                &crate::crypto::FixedKeyProvider::new(42),
            )
            .unwrap(),
        );

        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let file = lib.join("racer.txt");
        std::fs::write(&file, "racermarker content").unwrap();
        let canonical = file.canonicalize().unwrap();
        let rid = crate::store::record_id(&canonical);
        store
            .upsert_record(
                &rid,
                &crate::store::RecordMeta {
                    kind: crate::model::MediaKind::Document,
                    state: crate::store::RecordState::Indexed,
                    size_bytes: 20,
                    modified_unix: 1_700_000_000,
                    folder_id: "rfolder".into(),
                },
                &crate::store::RecordSecret {
                    path: canonical.to_string_lossy().into_owned(),
                    name: "racer.txt".into(),
                    extension: "txt".into(),
                    text: "racermarker content".into(),
                    width: None,
                    height: None,
                    timestamp_seconds: None,
                    ocr: false,
                    warning: None,
                },
                None,
                None,
            )
            .unwrap();

        let index = Arc::new(RwLock::new(SearchIndex::build_with_media(&[], &[])));
        let revision = Arc::new(AtomicU64::new(1));
        let publication = Arc::new(Mutex::new(()));

        // Publication A: halts inside the builder, which runs AFTER the store has
        // been snapshotted but BEFORE anything is installed.
        let (a_captured_tx, a_captured_rx) = std::sync::mpsc::channel::<usize>();
        let (a_release_tx, a_release_rx) = std::sync::mpsc::channel::<()>();
        let a = {
            // The SAME index, revision and gate as the outer scope: A must be a
            // real publication through the real pipeline, not a private sandbox.
            let (index, revision, publication) =
                (index.clone(), revision.clone(), publication.clone());
            let a_store = store.clone();
            std::thread::spawn(move || {
                publish_store_corpus(&a_store, &index, &revision, &publication, |records, occ| {
                    a_captured_tx.send(records.len()).expect("signal captured");
                    a_release_rx
                        .recv_timeout(Duration::from_secs(5))
                        .expect("release A");
                    SearchIndex::build_with_media(records, occ)
                })
                .expect("A publishes")
            })
        };

        // A has snapshotted the store and is parked before install.
        let a_saw = a_captured_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("A must reach the pre-install boundary");
        assert_eq!(
            a_saw, 1,
            "A must have captured the real record before the deletion"
        );

        // While A is parked, the user removes that record for real.
        store.delete_record(&rid).unwrap();
        assert!(
            store.load_all().unwrap().0.is_empty(),
            "the store really is empty now"
        );

        // The PRODUCTION gate must now be held by A. This is the assertion that
        // fails if the acquisition inside publish_store_corpus is removed.
        let gate_held = publication.try_lock().is_err();
        // Always let A finish BEFORE asserting, so a failure cannot strand a
        // parked thread.
        a_release_tx.send(()).expect("release A");
        a.join().expect("A joins");

        assert!(
            gate_held,
            "the production pipeline must hold the shared publication gate from before the \
             store read until after install; try_lock succeeded while A was parked, so the \
             gate is not being held across the pipeline"
        );

        // Now a second publication runs through the same production helper. It can
        // only read the store after A installed, so it necessarily sees the
        // deletion and publishes a corpus with no phantom record.
        let outcome = publish_store_corpus(
            &store,
            &index,
            &revision,
            &publication,
            SearchIndex::build_with_media,
        )
        .expect("B publishes");
        assert_eq!(
            outcome.n_records, 0,
            "B must publish the post-deletion store"
        );
        assert_eq!(
            index.read().unwrap().len(),
            0,
            "the published corpus must contain no resurrected record"
        );
        assert!(
            revision.load(Ordering::SeqCst) >= 3,
            "both publications must have advanced the revision, got {}",
            revision.load(Ordering::SeqCst)
        );
    }

    /// Control proving the regression is non-vacuous: WITHOUT the ordering, the
    /// same two snapshots really do leave a phantom record behind.
    #[test]
    fn control_an_ungated_stale_install_really_does_resurrect_a_removed_record() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(
            &dir.path().join("index.sqlite"),
            &crate::crypto::FixedKeyProvider::new(42),
        )
        .unwrap();
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let file = lib.join("racer.txt");
        std::fs::write(&file, "racermarker content").unwrap();
        let canonical = file.canonicalize().unwrap();
        let rid = crate::store::record_id(&canonical);
        store
            .upsert_record(
                &rid,
                &crate::store::RecordMeta {
                    kind: crate::model::MediaKind::Document,
                    state: crate::store::RecordState::Indexed,
                    size_bytes: 20,
                    modified_unix: 1_700_000_000,
                    folder_id: "rfolder".into(),
                },
                &crate::store::RecordSecret {
                    path: canonical.to_string_lossy().into_owned(),
                    name: "racer.txt".into(),
                    extension: "txt".into(),
                    text: "racermarker content".into(),
                    width: None,
                    height: None,
                    timestamp_seconds: None,
                    ocr: false,
                    warning: None,
                },
                None,
                None,
            )
            .unwrap();

        let (records_before, _) = store.load_all().unwrap();
        let stale = SearchIndex::build_with_media(&records_before, &[]);

        store.delete_record(&rid).unwrap();
        let (records_after, _) = store.load_all().unwrap();
        assert_eq!(records_before.len(), 1);
        assert_eq!(records_after.len(), 0);

        // SearchIndex has no Clone, so the two corpora are built independently.
        let fresh_again = SearchIndex::build_with_media(&records_after, &[]);
        let index = Arc::new(RwLock::new(SearchIndex::build_with_media(&[], &[])));
        let revision = AtomicU64::new(1);

        // The fresh corpus publishes first, then the older pre-built corpus
        // installs late: exactly the interleaving the gate prevents.
        publish_corpus(&index, &revision, fresh_again);
        assert_eq!(index.read().unwrap().len(), 0);
        publish_corpus(&index, &revision, stale);

        assert_eq!(
            index.read().unwrap().len(),
            1,
            "CONTROL: installing a stale pre-built corpus really does resurrect the removed \
             record, so the gated test is asserting something non-trivial"
        );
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
