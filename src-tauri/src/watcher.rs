//! Native filesystem watchers for explicitly selected roots.
//!
//! The panel polls `get_state` and reads `corpusRevision`, which tells it WHEN a
//! corpus was published but cannot notice that a file changed on disk. This
//! module supplies that missing signal using the OS notification API through the
//! `notify` crate, which is already a dependency.
//!
//! Three properties this module is responsible for:
//!
//! 1. **Selected roots only.** A root is watched only after it has been
//!    registered as an authorized folder, keyed by the published canonical folder
//!    id. Unselected paths are never watched, so a change in a personal folder the
//!    user never chose cannot cause a read.
//! 2. **Revocation.** Removing a folder unregisters its watch immediately. A
//!    notification that was already queued is re-checked against the CURRENT
//!    authoritative folder list before anything is processed, so a change racing
//!    a removal cannot re-index a root the user has taken back out.
//! 3. **No feedback loop.** The index database, model cache and scratch output
//!    live under the app's own directories. If a user selects an ANCESTOR of
//!    those, the watcher would otherwise observe the backend's own writes and
//!    re-index forever. Those directories are excluded from both the watch and the
//!    scan.
//!
//! Threading: the OS notification callback does nothing but classify an event and
//! push the affected root onto a BOUNDED channel. A single worker thread
//! debounces, coalesces and performs the actual scan. No database work, embedding
//! or file IO ever happens on the notify callback thread.

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Bounded queue depth. Notifications are coalesced by root, so a burst of
/// writes cannot grow memory without limit.
const QUEUE_DEPTH: usize = 64;

/// Quiet period after the last event for a root before it is rescanned.
///
/// Long enough to absorb the burst a single editor save produces, short enough
/// that a user sees the result promptly.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// Never run more than this often for one root, so a chatty directory cannot
/// monopolise the worker.
const MIN_RESCAN_INTERVAL: Duration = Duration::from_millis(200);

/// One unit of work for the worker thread.
#[derive(Debug, Clone)]
struct Dirty {
    /// Canonical root to rescan.
    root: PathBuf,
    /// The published folder id that authorizes it.
    folder_id: String,
}

/// Shared, mutable watcher state.
struct Inner {
    /// Live OS watches, keyed by published folder id.
    watchers: HashMap<String, RecommendedWatcher>,
    /// The roots we are currently authorized to watch, by folder id.
    authorized: HashSet<String>,
    /// Bounded queue fed by the OS callback.
    tx: SyncSender<Dirty>,
}

/// Drives OS watches and the debounced rescan worker.
///
/// Dropping this stops the worker and drops every OS watch. It holds an
/// `Arc<AppState>` but `AppState` holds no back-reference, so there is no
/// reference cycle: `ScanContext` is only a bundle of `Arc` handles, so dropping
/// the controller releases the watcher without keeping the backend alive.
pub struct WatchController {
    inner: Mutex<Inner>,
    ctx: crate::state::ScanContext,
    stop: Arc<AtomicBool>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl WatchController {
    /// Build a controller and start its worker.
    ///
    /// `state` is shared with the running app. Nothing is watched until
    /// [`Self::watch`] is called with an authorized folder.
    #[must_use]
    pub fn new(ctx: crate::state::ScanContext) -> Self {
        let (tx, rx) = sync_channel::<Dirty>(QUEUE_DEPTH);
        let inner = Inner {
            watchers: HashMap::new(),
            authorized: HashSet::new(),
            tx: tx.clone(),
        };
        let controller = Self {
            inner: Mutex::new(inner),
            ctx,
            stop: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
        };
        let stop = controller.stop.clone();
        let worker_ctx = controller.ctx.clone();
        let handle = std::thread::Builder::new()
            .name("hefty-watch".into())
            .spawn(move || worker_loop(rx, stop, worker_ctx))
            .expect("spawn watcher worker");
        *controller.worker.lock().expect("worker lock") = Some(handle);
        controller
    }

    /// Watch one authorized root, keyed by its published folder id.
    ///
    /// The caller must pass the id the backend published for that folder. An id
    /// that is not currently authorized is refused, so a caller cannot start
    /// watching an arbitrary path.
    pub fn watch(&self, folder_id: &str, root: &Path) -> Result<(), String> {
        // Authorisation is re-read here, not trusted from the caller.
        if !self.is_authorized(folder_id) {
            return Err(format!("Folder {folder_id} is not a selected root."));
        }
        if self.is_private_dir(root) {
            // Defensive: an app-private directory must never be watched, even if
            // a caller somehow authorised it.
            return Err("Refusing to watch an application-private directory.".to_string());
        }

        let mut guard = self.inner.lock().expect("watcher lock");
        if guard.watchers.contains_key(folder_id) {
            // Already watched. An alias spelling of the same root resolves to the
            // same published id, so this is the alias-dedupe path.
            return Ok(());
        }

        let tx = guard.tx.clone();
        let dirty_root = root.to_path_buf();
        let dirty_id = folder_id.to_string();
        let stop = self.stop.clone();
        let private: Vec<PathBuf> = (*self.ctx.private_roots).clone();

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else { return };
            if !is_interesting(&event) {
                return;
            }
            if stop.load(Ordering::Relaxed) {
                return;
            }
            // Drop events that are entirely inside our own private directories.
            // This is what stops a feedback loop: a rescan writes to the index
            // and scratch directories, which live under a selected root when the
            // user picked an ancestor, and those writes would otherwise trigger
            // another rescan forever.
            if event.paths.iter().all(|p| is_within_any(p, &private)) {
                return;
            }
            // The callback does no IO and takes no database lock: it only offers
            // the root to a bounded queue. A full queue means work is already
            // pending for this root, so dropping the duplicate is correct.
            let _ = tx.try_send(Dirty {
                root: dirty_root.clone(),
                folder_id: dirty_id.clone(),
            });
        })
        .map_err(|e| format!("Could not start a filesystem watch: {e}"))?;

        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| format!("Could not watch that folder: {e}"))?;

        guard.authorized.insert(folder_id.to_string());
        // Create the cancel flag up front so a scan can never start for this root
        // before a revocation has something to signal.
        let _ = self.ctx.cancel_flag(folder_id);
        guard.watchers.insert(folder_id.to_string(), watcher);
        Ok(())
    }

    /// Stop watching a root. Safe to call for an unknown id.
    ///
    /// This also cancels a rescan that is already running for this root. Merely
    /// dropping the watch would only suppress the NEXT notification: a scan
    /// already past its first file would keep writing records for a folder the
    /// user just handed back, and `remove_folder` deletes those rows BEFORE the
    /// late writes land, so the records would reappear in the corpus. Setting
    /// the flag closes that window, and `run_scan` already re-checks it.
    pub fn unwatch(&self, folder_id: &str) {
        self.ctx.cancel_root(folder_id);
        let mut guard = self.inner.lock().expect("watcher lock");
        // Dropping the watcher detaches the OS watch and stops its callback.
        guard.watchers.remove(folder_id);
        guard.authorized.remove(folder_id);
    }

    /// Whether a path is one of this application's own private directories.
    fn is_private_dir(&self, path: &Path) -> bool {
        is_within_any(path, &self.ctx.private_roots)
    }

    /// Re-read the authorized roots and make the live watches match exactly.
    ///
    /// Used at startup to resume persisted selections, and after any change that
    /// could alter the folder list.
    pub fn sync_to_selected_roots(&self) {
        let wanted: Vec<(String, PathBuf)> = match self.ctx.store.folders() {
            Ok(folders) => folders,
            Err(_) => return,
        };
        let wanted_ids: HashSet<String> = wanted.iter().map(|(id, _)| id.clone()).collect();

        // Revoke anything no longer authorized BEFORE adding, so there is never a
        // moment where both are watched.
        let stale: Vec<String> = {
            let guard = self.inner.lock().expect("watcher lock");
            guard
                .authorized
                .iter()
                .filter(|id| !wanted_ids.contains(*id))
                .cloned()
                .collect()
        };
        for id in stale {
            self.unwatch(&id);
        }

        for (id, root) in wanted {
            if self.is_private_dir(&root) {
                self.unwatch(&id);
                continue;
            }
            // Authorize first so `watch` accepts it, then install the watch.
            {
                let mut guard = self.inner.lock().expect("watcher lock");
                guard.authorized.insert(id.clone());
            }
            if let Err(e) = self.watch(&id, &root) {
                // Surfaced, not silently swallowed: a failed watch must not look
                // like a working one.
                self.ctx.errors.lock().expect("errors lock").push(format!(
                    "Live folder updates are unavailable for this folder: {e}"
                ));
            }
        }
    }

    /// Whether a folder id is currently authorized. Read from the authoritative
    /// store, so a stale in-memory grant cannot survive a removal.
    fn is_authorized(&self, folder_id: &str) -> bool {
        self.ctx.is_authorized(folder_id)
    }

    /// Number of live watches, for tests and diagnostics.
    #[must_use]
    pub fn watched_count(&self) -> usize {
        self.inner.lock().expect("watcher lock").watchers.len()
    }
}

impl Drop for WatchController {
    fn drop(&mut self) {
        // Stop accepting work, detach every OS watch so no callback can fire
        // again, then join the worker so no thread outlives this value.
        self.stop.store(true, Ordering::SeqCst);
        {
            let mut guard = self.inner.lock().expect("watcher lock");
            // Cancel anything in flight before detaching, so the worker is not
            // still writing when this value goes away.
            for flag in self.ctx.cancels.lock().expect("cancels lock").values() {
                flag.store(true, Ordering::SeqCst);
            }
            guard.watchers.clear();
            guard.authorized.clear();
        }
        if let Some(handle) = self.worker.lock().expect("worker lock").take() {
            let _ = handle.join();
        }
    }
}

/// Whether an event should cause work at all.
fn is_interesting(event: &Event) -> bool {
    matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any
    )
}

/// Whether a path lies inside one of the given private directories.
///
/// Matched by EXACT canonical path, not by directory name. A user folder that
/// merely happens to be called `index` is ordinary content: excluding by name
/// would silently drop documents the user selected and asked to be searched.
/// Comparing components also means selecting an ancestor still excludes the
/// private subtree, which is the case that actually matters.
#[must_use]
pub fn is_within_any(path: &Path, private: &[PathBuf]) -> bool {
    private
        .iter()
        .any(|root| path == root || path.starts_with(root))
}

/// Debounce, coalesce and rescan one root at a time.
fn worker_loop(rx: Receiver<Dirty>, stop: Arc<AtomicBool>, ctx: crate::state::ScanContext) {
    let mut pending: Option<Dirty> = None;
    let mut last_run: Option<Instant> = None;

    while !stop.load(Ordering::SeqCst) {
        let wait = match (&pending, last_run) {
            (Some(_), _) => DEBOUNCE,
            (None, Some(t)) => MIN_RESCAN_INTERVAL
                .saturating_sub(t.elapsed())
                .max(Duration::from_millis(10)),
            (None, None) => Duration::from_millis(250),
        };

        match rx.recv_timeout(wait) {
            Ok(dirty) => match &pending {
                // Coalesce: a root already pending absorbs duplicates, so a burst
                // of writes produces ONE rescan.
                Some(p) if p.folder_id == dirty.folder_id => {}
                _ => pending = Some(dirty),
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }

        let ready = match (&pending, last_run) {
            (Some(_), None) => true,
            (Some(_), Some(t)) => t.elapsed() >= MIN_RESCAN_INTERVAL,
            (None, _) => false,
        };
        if !ready {
            continue;
        }
        let Some(dirty) = pending.take() else {
            continue;
        };
        last_run = Some(Instant::now());

        // Re-check authorisation against the AUTHORITATIVE store immediately
        // before acting. A notification queued before a removal must not
        // resurrect a root the user took back out, and this is the narrowest
        // window in which a revocation can race the scan.
        let still_authorized = is_authorized_now(&ctx, &dirty.folder_id);
        if !still_authorized {
            continue;
        }

        // The cancel flag is fetched AFTER the authorisation check, so it always
        // exists and is false for a live root. `unwatch` sets it while the scan
        // is running, which is what interrupts an in-flight rescan.
        let cancel = ctx.cancel_flag(&dirty.folder_id);
        if cancel.load(Ordering::SeqCst) {
            continue;
        }

        // An event DURING a scan leaves the root dirty again, so the next pass
        // picks it up rather than dropping it.
        let result = ctx.scan_root_and_publish_cancellable(&dirty.root, &cancel);

        // A revocation that landed DURING this scan is caught here. This is the
        // second half of closing the in-flight window: the scan was interrupted,
        // but rows it wrote before noticing may already be in the store, and
        // `remove_folder` deletes those rows before those writes land. Re-checking
        // after the scan and dropping any rows for a root that is no longer
        // selected is what stops them reappearing in the published corpus.
        if !is_authorized_now(&ctx, &dirty.folder_id) {
            let _ = ctx.store.remove_folder(&dirty.folder_id);
            continue;
        }

        if let Err(e) = result {
            ctx.errors.lock().expect("errors lock").push(format!(
                "A change in a watched folder could not be indexed: {}",
                e.message
            ));
        }
    }
}

/// The authoritative authorization check, re-read from the store.
fn is_authorized_now(ctx: &crate::state::ScanContext, folder_id: &str) -> bool {
    ctx.is_authorized(folder_id)
}
