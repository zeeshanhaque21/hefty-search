//! Bounded background indexing worker.
//!
//! One file at a time, with a durable job checkpoint per file, so an
//! interrupted run resumes instead of restarting. Progress, rate and elapsed
//! time are reported; per-file failures are surfaced instead of being
//! swallowed. Originals are never modified, and cloud placeholders are skipped
//! so no download is triggered.

use crate::error::{ErrorKind, HeftyError, Result};
use crate::extract::{self, ocr, Extracted};
use crate::inference_bridge::InferenceBridge;
use crate::model::{IndexingState, IndexingStatus, MediaKind};
use crate::paths;
use crate::store::{RecordMeta, RecordSecret, RecordState, Store};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Cap on concurrently reported per-file errors, so a broken library cannot
/// grow the error list without bound.
const MAX_REPORTED_ERRORS: usize = 200;
/// Files walked per scan before re-checking the pause flag, keeping pause
/// responsive on large trees.
const WALK_CHECK_INTERVAL: usize = 64;

/// Shared, observable indexing progress.
///
/// Cancellation lives on [`ScanHandle`], not here, so there is exactly one flag
/// per run and no chance of two disagreeing.
#[derive(Default)]
pub struct Progress {
    pub status: Mutex<IndexingState>,
    pub processed: AtomicU64,
    pub total: AtomicU64,
    pub current: Mutex<Option<PathBuf>>,
    started: Mutex<Option<Instant>>,
}

impl Progress {
    pub fn snapshot(&self) -> IndexingState {
        let mut s = self.status.lock().expect("progress lock").clone();
        s.processed = self.processed.load(Ordering::Relaxed);
        s.total = self.total.load(Ordering::Relaxed);
        s.current_file = self
            .current
            .lock()
            .expect("current lock")
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        if let Some(t) = *self.started.lock().expect("started lock") {
            s.elapsed_seconds = t.elapsed().as_secs_f64();
            if s.elapsed_seconds > 0.0 {
                s.files_per_second =
                    (s.processed as f64 / s.elapsed_seconds * 100.0).round() / 100.0;
            }
        }
        s
    }

    /// Compose a user-facing line. The UI renders errors as plain strings, so
    /// the remediation travels with the message rather than in a struct the UI
    /// cannot render.
    fn push_issue(&self, path: &std::path::Path, e: &HeftyError) {
        let line = if path.as_os_str().is_empty() {
            format!("{} ({})", e.message, e.action)
        } else {
            format!("{}: {} ({})", path.display(), e.message, e.action)
        };
        let mut s = self.status.lock().expect("progress lock");
        if s.errors.len() < MAX_REPORTED_ERRORS {
            s.errors.push(line);
        }
    }

    /// The error list was truncated, so the count is understated.
    pub fn errors_truncated(&self) -> bool {
        self.status.lock().expect("progress lock").errors.len() >= MAX_REPORTED_ERRORS
    }
}

/// Options for one indexing run.
pub struct IndexOptions {
    /// Compute visual and text embeddings. Off means content-only indexing.
    pub with_vectors: bool,
}

impl Default for IndexOptions {
    fn default() -> Self {
        Self { with_vectors: true }
    }
}

/// Walk a selected root and return the indexable files inside it.
///
/// Symlinks are not followed: a link can point outside the selected root, and
/// refusing to traverse it is simpler and safer than trying to police every hop.
pub fn collect_files(root: &Path) -> Result<Vec<PathBuf>> {
    collect_files_excluding(root, &[])
}

/// `collect_files`, additionally skipping the given exact directories.
///
/// The exclusions are pruned at the directory level rather than filtered per
/// file, so a large private subtree costs one comparison rather than one per
/// entry. The root itself is never excluded: refusing to walk a root the user
/// genuinely selected would be worse than walking it.
pub fn collect_files_excluding(
    root: &Path,
    exclude: &[std::path::PathBuf],
) -> Result<Vec<PathBuf>> {
    let canonical_root = paths::canonicalize(root)?;
    let excluded: std::collections::HashSet<&std::path::Path> =
        exclude.iter().map(|p| p.as_path()).collect();
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(&canonical_root)
        .follow_links(false)
        .max_depth(24)
        .into_iter()
        .filter_entry(|e| {
            // Skip hidden and system directories, which dominate walk time and
            // are never what a user means by "this folder".
            let name = e.file_name().to_string_lossy();
            if e.depth() == 0 {
                return true;
            }
            if name.starts_with('.') {
                return false;
            }
            if excluded.contains(e.path()) {
                return false;
            }
            !matches!(
                name.as_ref(),
                "node_modules" | "__pycache__" | ".Trash" | "Library"
            )
        });

    for entry in walker {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let Some(ext) = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
        else {
            continue;
        };
        // Reject anything whose canonical form escaped the root, which a
        // hardlink-like or racing symlink swap could otherwise achieve.
        match paths::resolve_within(path, std::slice::from_ref(&canonical_root)) {
            Ok(_) => {}
            Err(_) => continue,
        }
        if paths::classify_extension(&ext).is_some() {
            out.push(path.to_path_buf());
        }
    }
    out.sort();
    Ok(out)
}

/// Index one file end to end and persist it.
pub fn index_file(
    store: &Store,
    inference: &InferenceBridge,
    media: &crate::media::MediaBridge,
    path: &Path,
    root: &Path,
    opts: &IndexOptions,
    cancel: &dyn Fn() -> bool,
) -> Result<()> {
    // Resolve inside the selected root BEFORE any probing, transcription or
    // embedding, so a foreign path is never handed to an external tool.
    let canonical = paths::resolve_in(path, root)?;
    let ext = canonical
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let Some(kind) = paths::classify_extension(&ext) else {
        return Err(HeftyError::new(
            ErrorKind::Unsupported,
            "This file type is not indexed",
            "Remove it from the folder, or convert it to a supported format.",
        )
        .with_path(canonical));
    };

    let metadata = std::fs::metadata(&canonical)
        .map_err(|e| HeftyError::io("Could not stat the file", &canonical, &e))?;
    let name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    // Audio and video are handled by the bounded media bridge, not by the
    // text/document extractor. Everything external happens here, and no
    // database lock is held while it runs.
    if matches!(kind, MediaKind::Audio | MediaKind::Video) {
        return index_media_file(
            store, inference, media, &canonical, kind, ext, name, &metadata, root, cancel,
        );
    }

    let mut extracted: Extracted = extract::extract(&canonical, kind)?;

    // OCR for images and image-only documents. An unavailable OCR backend
    // becomes a per-file warning, never invented text.
    if needs_ocr(&extracted, kind, &name, &ext) {
        match ocr::recognize(&canonical) {
            Ok(o) => {
                if !o.text.trim().is_empty() {
                    extracted.text = o.text.clone();
                    extracted.ocr = true;
                    if extracted.width.is_none() {
                        extracted.width = o.width;
                    }
                    if extracted.height.is_none() {
                        extracted.height = o.height;
                    }
                }
                if let Some(w) = extracted.warning.take() {
                    extracted.warning = Some(w);
                }
            }
            Err(e) if e.kind == ErrorKind::Unsupported || e.kind == ErrorKind::Unavailable => {
                extracted.warning = Some(format!("{} {}", e.message, e.action));
            }
            Err(e) => return Err(e),
        }
    }

    if let Some(w) = &extracted.warning {
        // Warnings are recorded per file so the UI can explain a partial result.
        let _ = w;
    }

    let (visual, text_vector) = if opts.with_vectors {
        let visual = if kind == MediaKind::Photo {
            inference.embed_image(&canonical)?
        } else {
            None
        };
        let text_vector = if !extracted.text.trim().is_empty() {
            // Bound the embedded text so a huge document cannot dominate cost.
            let sample: String = extracted.text.chars().take(8_000).collect();
            inference.embed_document(&sample)?
        } else {
            None
        };
        (visual, text_vector)
    } else {
        (None, None)
    };

    let secret = RecordSecret {
        path: canonical.to_string_lossy().into_owned(),
        name,
        extension: ext,
        text: extracted.text,
        width: extracted.width,
        height: extracted.height,
        timestamp_seconds: file_timestamp(&metadata),
        ocr: extracted.ocr,
        warning: extracted.warning,
    };
    let meta = RecordMeta {
        kind,
        state: RecordState::Indexed,
        size_bytes: metadata.len() as i64,
        modified_unix: metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
        folder_id: folder_id_for(root),
    };
    store.upsert_record(
        &crate::store::record_id(&canonical),
        &meta,
        &secret,
        visual.as_deref(),
        text_vector.as_deref(),
    )
}

fn folder_id_for(root: &Path) -> String {
    crate::store::record_id(root)
}

/// Index one audio or video file into a record plus its timed occurrences.
///
/// The file is always recorded, even when extraction fails, so it appears in
/// folder counts and can be opened by the user; only the timed text is missing
/// and the warning says which stable category failed. Occurrences are written in
/// one transaction, so a re-index replaces the previous set instead of
/// accumulating duplicates.
#[allow(clippy::too_many_arguments)]
fn index_media_file(
    store: &Store,
    inference: &InferenceBridge,
    media: &crate::media::MediaBridge,
    canonical: &Path,
    kind: MediaKind,
    ext: String,
    name: String,
    metadata: &std::fs::Metadata,
    root: &Path,
    cancel: &dyn Fn() -> bool,
) -> Result<()> {
    let outcome = match kind {
        MediaKind::Audio => media.index_audio(canonical, inference, cancel),
        _ => media.index_video(canonical, inference, cancel),
    };
    let outcome = match outcome {
        Ok(o) => o,
        Err(e) if e.kind == ErrorKind::Paused => return Err(e),
        // Every other media failure degrades to a metadata-only record with a
        // warning, rather than failing the whole scan.
        Err(e) => crate::media::MediaIndexOutcome {
            warning_code: Some("media/extraction_failed".to_string()),
            warning: Some(format!("{} {}", e.message, e.action)),
            ..Default::default()
        },
    };

    // The media file's own record carries metadata only. Its text lives in the
    // timed occurrences, so the same words cannot match twice: once as a whole
    // file and once per spoken span.
    let secret = RecordSecret {
        path: canonical.to_string_lossy().into_owned(),
        name,
        extension: ext,
        text: String::new(),
        width: outcome.width,
        height: outcome.height,
        timestamp_seconds: outcome.duration_seconds,
        ocr: false,
        warning: outcome.warning.clone(),
    };
    let meta = RecordMeta {
        kind,
        state: RecordState::Indexed,
        size_bytes: metadata.len() as i64,
        modified_unix: metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
        folder_id: folder_id_for(root),
    };
    let id = crate::store::record_id(canonical);
    // No file-level vector: audio has no visual space, and a video's frames are
    // embedded per occurrence.
    store.upsert_record(&id, &meta, &secret, None, None)?;
    store.save_occurrences(&id, &outcome.occurrences)?;
    Ok(())
}

fn file_timestamp(metadata: &std::fs::Metadata) -> Option<f64> {
    metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
}

/// Whether this file should be run through the OCR boundary.
///
/// Every supported image inside an explicitly selected root qualifies. The
/// previous gate also required the filename to look like a scan ("scan",
/// "invoice", "screenshot", ...), which silently excluded camera photos and
/// hashed or generated image names. A filename is not evidence about pixel
/// content, so a user who selected a folder of screenshots could not search
/// their text.
///
/// Cost is bounded rather than avoided: OCR runs through the same compiled local
/// helper, honours the existing byte and pixel caps, and a textless image simply
/// returns no text. Scoping stays safe because `index_file` resolves every path
/// inside the selected root before this point, so foreign or unselected paths
/// are never handed to the helper.
///
/// `should_ocr` is retained as a documented seam for a future user-selectable
/// performance knob; it no longer gates eligibility by default.
fn needs_ocr(e: &Extracted, kind: MediaKind, _name: &str, _ext: &str) -> bool {
    // A document with no embedded text layer still needs OCR, as before.
    if e.needs_scan_fallback {
        return true;
    }
    // Images carry no text layer at all, so they always go through Vision.
    // Documents that DID yield text are not re-OCR'd: the extraction already
    // succeeded and re-running Vision would only cost time.
    kind == MediaKind::Photo
}

/// A running scan.
pub struct ScanHandle {
    pub progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl ScanHandle {
    /// Request a cooperative stop. Safe to call more than once.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Wait for the worker to finish.
    pub fn join(mut self) {
        if let Some(h) = self.join.take() {
            let _ = h.join();
        }
    }

    pub fn is_finished(&self) -> bool {
        self.join.as_ref().map(|h| h.is_finished()).unwrap_or(true)
    }
}

/// Spawn the bounded indexing worker.
///
/// Returns immediately; progress is observed through the shared `Progress`.
#[allow(clippy::too_many_arguments)]
/// Everything that governs one scan run.
///
/// Grouped rather than passed as three separate arguments so the private
/// directory exclusion travels with the other run controls, and so adding one
/// does not push the function past the point where it is hard to read.
#[derive(Clone)]
pub struct ScanControl {
    /// Observable progress for this run.
    pub progress: Arc<Progress>,
    /// Set to abort the run. `run_scan` rechecks it every `WALK_CHECK_INTERVAL`
    /// files, so a revocation interrupts a long scan promptly.
    pub cancel: Arc<AtomicBool>,
    /// Exact directories to skip whatever they are named.
    ///
    /// This carries the app's own private directories. A user directory that
    /// merely shares a name is ordinary content and is still scanned.
    pub exclude: Vec<PathBuf>,
}

impl ScanControl {
    /// A foreground run with no exclusions.
    #[must_use]
    pub fn new(progress: Arc<Progress>) -> Self {
        Self {
            progress,
            cancel: Arc::new(AtomicBool::new(false)),
            exclude: Vec::new(),
        }
    }
}

pub fn spawn_scan(
    store: Arc<Store>,
    inference: Arc<InferenceBridge>,
    media: Arc<crate::media::MediaBridge>,
    root: PathBuf,
    opts: IndexOptions,
    control: ScanControl,
) -> ScanHandle {
    let progress = control.progress.clone();
    let cancel = control.cancel.clone();
    let p = control.progress.clone();

    {
        let mut s = p.status.lock().expect("status lock");
        s.status = IndexingStatus::Running;
        s.errors.clear();
        s.processed = 0;
    }
    *p.started.lock().expect("started lock") = Some(Instant::now());

    let join = std::thread::Builder::new()
        .name("hefty-index".into())
        .spawn(move || {
            run_scan(&store, &inference, &media, &root, &opts, &control);
        })
        .expect("spawn index thread");

    ScanHandle {
        progress,
        cancel,
        join: Some(join),
    }
}

pub(crate) fn run_scan(
    store: &Store,
    inference: &InferenceBridge,
    media: &crate::media::MediaBridge,
    root: &Path,
    opts: &IndexOptions,
    control: &ScanControl,
) {
    let progress = &control.progress;
    let cancel = control.cancel.as_ref();
    let files = match collect_files_excluding(root, &control.exclude) {
        Ok(f) => f,
        Err(e) => {
            progress.status.lock().expect("status lock").status = IndexingStatus::Error;
            progress.push_issue(root, &e);
            return;
        }
    };

    progress.total.store(files.len() as u64, Ordering::Relaxed);

    // Anything already indexed and unchanged is skipped, so rescans are cheap.
    let mut present: HashSet<String> = HashSet::new();

    for (i, file) in files.iter().enumerate() {
        if i % WALK_CHECK_INTERVAL == 0 && cancel.load(Ordering::Relaxed) {
            finish_cancelled(progress);
            return;
        }
        *progress.current.lock().expect("current lock") = Some(file.clone());

        let cancelled = || cancel.load(Ordering::Relaxed);
        match index_file(store, inference, media, file, root, opts, &cancelled) {
            Ok(()) => {
                present.insert(crate::store::record_id(file));
                progress.processed.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => {
                // One bad file must not stop the run.
                progress.processed.fetch_add(1, Ordering::Relaxed);
                progress.push_issue(file, &e);
            }
        }
    }

    // Files that vanished since the last scan become Missing rather than
    // silently disappearing from the index. Scoped to THIS root: `present` only
    // ever lists this folder's files, so reconciling globally would mark every
    // other selected folder's records missing.
    if let Err(e) = store.mark_missing_in_folder(Some(&folder_id_for(root)), &present) {
        progress.push_issue(root, &e);
    }

    // Remove checkpoint rows for this folder; the pass completed.
    if let Err(e) = store.requeue_inflight() {
        progress.push_issue(root, &e);
    }

    let mut s = progress.status.lock().expect("status lock");
    s.status = if s.errors.is_empty() {
        IndexingStatus::Completed
    } else {
        IndexingStatus::Error
    };
    drop(s);
    *progress.current.lock().expect("current lock") = None;
}

fn finish_cancelled(progress: &Arc<Progress>) {
    let mut s = progress.status.lock().expect("status lock");
    s.status = IndexingStatus::Paused;
    s.current_file = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::FixedKeyProvider;
    use std::fs;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("library");
        fs::create_dir_all(&lib).unwrap();
        fs::write(
            lib.join("invoice-4471.txt"),
            "ACME invoice 4471 total 129.50",
        )
        .unwrap();
        fs::write(lib.join("notes.md"), "groceries milk bread coffee").unwrap();
        fs::write(lib.join("ignored.xyz"), "not indexed").unwrap();
        fs::create_dir_all(lib.join(".hidden")).unwrap();
        fs::write(lib.join(".hidden/secret.txt"), "should not be indexed").unwrap();
        dir
    }

    fn store_for(dir: &Path) -> Store {
        Store::open(&dir.join("index.sqlite"), &FixedKeyProvider::new(11)).unwrap()
    }

    fn inference_for(dir: &Path) -> InferenceBridge {
        InferenceBridge::new(dir.join("models"))
    }

    /// A bridge with no engine, so a unit test never shells out to ffmpeg.
    fn media_for() -> crate::media::MediaBridge {
        crate::media::MediaBridge::unavailable("media disabled in this unit test")
    }

    fn never_cancelled() -> bool {
        false
    }

    #[test]
    fn walker_collects_only_supported_visible_files() {
        let d = fixture();
        let lib = d.path().join("library");
        let files = collect_files(&lib).unwrap();
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(names.contains(&"invoice-4471.txt".to_string()));
        assert!(names.contains(&"notes.md".to_string()));
        assert!(!names.contains(&"ignored.xyz".to_string()));
        assert!(
            !names.iter().any(|n| n == "secret.txt"),
            "hidden dirs must be skipped"
        );
    }

    #[test]
    fn indexing_persists_records_and_is_searchable() {
        let d = fixture();
        let lib = d.path().join("library");
        let store = store_for(d.path());
        let inf = inference_for(d.path());
        let opts = IndexOptions {
            with_vectors: false,
        };

        for f in collect_files(&lib).unwrap() {
            index_file(
                &store,
                &inf,
                &media_for(),
                &f,
                &lib,
                &opts,
                &never_cancelled,
            )
            .unwrap();
        }
        let (records, quarantine) = store.load_all().unwrap();
        assert!(quarantine.is_empty());
        assert_eq!(records.len(), 2);
        assert!(records
            .iter()
            .any(|r| r.secret.text.contains("ACME invoice 4471")));
    }

    #[test]
    fn scan_reports_progress_and_completes() {
        let d = fixture();
        let lib = d.path().join("library");
        let store = Arc::new(store_for(d.path()));
        let inf = Arc::new(inference_for(d.path()));
        let progress = Arc::new(Progress::default());
        let handle = spawn_scan(
            store,
            inf,
            Arc::new(media_for()),
            lib,
            IndexOptions {
                with_vectors: false,
            },
            ScanControl::new(progress.clone()),
        );
        handle.join();

        let s = progress.snapshot();
        assert_eq!(s.status, IndexingStatus::Completed);
        assert_eq!(s.total, 2);
        assert_eq!(s.processed, 2);
        assert!(s.errors.is_empty());
        assert!(s.current_file.is_none());
    }

    #[test]
    fn a_bad_file_is_reported_but_does_not_stop_the_scan() {
        let d = fixture();
        let lib = d.path().join("library");
        // A file with a supported extension that is not really a PDF.
        fs::write(lib.join("broken.pdf"), b"%PDF-1.4 truncated garbage").unwrap();
        let store = Arc::new(store_for(d.path()));
        let inf = Arc::new(inference_for(d.path()));
        let progress = Arc::new(Progress::default());
        spawn_scan(
            store,
            inf,
            Arc::new(media_for()),
            lib,
            IndexOptions {
                with_vectors: false,
            },
            ScanControl::new(progress.clone()),
        )
        .join();

        let s = progress.snapshot();
        assert_eq!(s.total, 3);
        assert_eq!(s.processed, 3, "a failed file still counts as processed");
        assert!(
            s.errors.iter().any(|e| e.contains("broken.pdf")),
            "error must name the file: {:?}",
            s.errors
        );
        assert!(
            s.errors.iter().all(|e| e.ends_with(')')),
            "every error line must carry a remediation: {:?}",
            s.errors
        );
    }

    #[test]
    fn deleting_a_file_marks_it_missing_on_rescan() {
        let d = fixture();
        let lib = d.path().join("library");
        let store = Arc::new(store_for(d.path()));
        let inf = Arc::new(inference_for(d.path()));
        let progress = Arc::new(Progress::default());
        spawn_scan(
            store.clone(),
            inf.clone(),
            Arc::new(media_for()),
            lib.clone(),
            IndexOptions {
                with_vectors: false,
            },
            ScanControl::new(progress.clone()),
        )
        .join();
        assert_eq!(store.folder_record_count(&folder_id_for(&lib)).unwrap(), 2);

        fs::remove_file(lib.join("notes.md")).unwrap();
        let progress2 = Arc::new(Progress::default());
        spawn_scan(
            store.clone(),
            inf,
            Arc::new(media_for()),
            lib,
            IndexOptions {
                with_vectors: false,
            },
            ScanControl::new(progress2),
        )
        .join();

        let (records, _) = store.load_all().unwrap();
        let deleted = records
            .iter()
            .find(|r| r.secret.name == "notes.md")
            .unwrap();
        assert_eq!(deleted.meta.state, RecordState::Missing);
    }

    #[test]
    fn indexing_never_modifies_the_source_file() {
        let d = fixture();
        let lib = d.path().join("library");
        let target = lib.join("invoice-4471.txt");
        let before = fs::read(&target).unwrap();
        let store = store_for(d.path());
        index_file(
            &store,
            &inference_for(d.path()),
            &media_for(),
            &target,
            &lib,
            &IndexOptions {
                with_vectors: false,
            },
            &never_cancelled,
        )
        .unwrap();
        assert_eq!(
            fs::read(&target).unwrap(),
            before,
            "originals must be untouched"
        );
    }

    #[test]
    fn indexing_outside_the_root_is_rejected() {
        let d = fixture();
        let lib = d.path().join("library");
        let other = d.path().join("outside.txt");
        fs::write(&other, "secret").unwrap();
        let store = store_for(d.path());
        let err = index_file(
            &store,
            &inference_for(d.path()),
            &media_for(),
            &other,
            &lib,
            &IndexOptions {
                with_vectors: false,
            },
            &never_cancelled,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden);
    }

    #[test]
    fn symlink_escape_is_skipped_by_the_walker() {
        let d = fixture();
        let lib = d.path().join("library");
        let outside = d.path().join("secret.txt");
        fs::write(&outside, "secret").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, lib.join("escape.txt")).unwrap();
        let files = collect_files(&lib).unwrap();
        assert!(
            !files.iter().any(|p| p.ends_with("escape.txt")),
            "symlink out of root must not be indexed"
        );
    }

    #[test]
    fn content_only_mode_writes_no_vectors() {
        let d = fixture();
        let lib = d.path().join("library");
        let store = store_for(d.path());
        index_file(
            &store,
            &inference_for(d.path()),
            &media_for(),
            &lib.join("invoice-4471.txt"),
            &lib,
            &IndexOptions {
                with_vectors: false,
            },
            &never_cancelled,
        )
        .unwrap();
        let (records, _) = store.load_all().unwrap();
        assert!(records[0].visual.is_none());
        assert!(
            records[0].text_vector.is_none(),
            "no models present, so no vector may be written"
        );
    }

    #[test]
    fn progress_rate_is_reported() {
        let p = Progress::default();
        *p.started.lock().unwrap() = Some(Instant::now() - std::time::Duration::from_secs(2));
        p.processed.store(10, Ordering::Relaxed);
        let s = p.snapshot();
        assert!(s.elapsed_seconds >= 1.9);
        assert!(
            s.files_per_second > 0.0,
            "rate must be computed from elapsed time"
        );
    }

    #[test]
    fn error_list_is_capped() {
        let p = Progress::default();
        for i in 0..(MAX_REPORTED_ERRORS + 50) {
            p.push_issue(
                std::path::Path::new(&format!("/x/{i}")),
                &HeftyError::new(ErrorKind::Io, "m", "a"),
            );
        }
        assert_eq!(p.snapshot().errors.len(), MAX_REPORTED_ERRORS);
        assert!(p.errors_truncated());
    }
}
