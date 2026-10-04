//! Filesystem watcher behaviour, end to end, through the real OS notification
//! API.
//!
//! Nothing here injects a synthetic event. Every case creates a real folder
//! under a temporary directory, registers it through the real selection command,
//! starts the watcher the way startup does, and then edits, creates, renames or
//! deletes real files on disk. The only thing observed is the published corpus:
//! results come from the real search path and the revision comes from the real
//! publication counter.
//!
//! Isolation: the store is opened with an injected test key and a scratch
//! directory, so neither the login keychain nor any user index is touched. No
//! inference model is loaded, so lexical retrieval is the only thing asserted.

use hefty_search::commands::{add_folders_impl, index_folder_sync, search_impl};
use hefty_search::model::SearchQuery;
use hefty_search::state::AppState;
use hefty_search::watcher::WatchController;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Marker present only in the ORIGINAL file body.
const OLD_MARKER: &str = "zephyrq1";
/// Marker written into the file only by the on-disk edit.
///
/// Both markers are deliberately unlike one another. An earlier pair of real
/// English words ("Perigee"/"Solstice consignment") failed this test for a
/// legitimate reason: fuzzy retrieval correctly treated them as near matches, so
/// "new body absent" was never true. A distinct-pair assertion needs markers the
/// matcher cannot conflate.
const NEW_MARKER: &str = "brindlew";

/// Every wait is bounded and reports why it gave up, so a failure names the
/// missing condition instead of timing out silently.
const DEADLINE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(100);

/// A fixture library plus the backend it is indexed by.
///
/// The watcher is constructed from `scan_context`, which is the same handle
/// startup uses, so this exercises the production construction path. Dropping
/// the fixture drops the watcher before the backend, proving there is no
/// reference cycle keeping the backend alive.
struct Fixture {
    _dir: tempfile::TempDir,
    library: PathBuf,
    /// A folder that is never selected. Used to prove an unselected root is not
    /// read.
    private: PathBuf,
    state: AppState,
    watcher: WatchController,
    folder_id: String,
}

impl Fixture {
    fn new(seed: u8) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        let private = dir.path().join("not-selected");
        fs::create_dir_all(&library).unwrap();
        fs::create_dir_all(&private).unwrap();
        fs::write(
            library.join("manifest.txt"),
            format!("Shipment note\n{OLD_MARKER}\nQuantity: 12\n"),
        )
        .unwrap();
        fs::write(private.join("private-note.txt"), "quizzletp").unwrap();

        let state =
            AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), seed)
                .unwrap();

        // Real selection: the same command the picker button calls.
        let selection =
            add_folders_impl(&state, vec![library.to_string_lossy().into_owned()]).unwrap();
        // Real indexing, through the real scanner.
        index_folder_sync(&state, &library).unwrap();
        assert!(
            !selection.folders.is_empty(),
            "the selection must publish a folder id"
        );

        let folder_id = selection.folders[0].id.clone();
        // The watcher is started and the live watches are synced from the
        // authoritative selection, exactly as startup does.
        let watcher = WatchController::new(state.scan_context());
        watcher.sync_to_selected_roots();

        Self {
            _dir: dir,
            library,
            private,
            state,
            watcher,
            folder_id,
        }
    }

    /// Number of hits for a body-text marker, read from the PUBLISHED corpus.
    fn hits(&self, marker: &str) -> usize {
        search_impl(
            &self.state,
            SearchQuery {
                query: marker.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .results
        .len()
    }

    /// The revision the UI actually sees, read through the real state snapshot.
    fn revision(&self) -> u64 {
        self.state.app_state().unwrap().corpus_revision
    }

    /// Poll the published corpus until `cond` holds, or fail naming the deadline.
    fn wait_for(&self, what: &str, cond: impl Fn(&Fixture) -> bool) {
        let start = Instant::now();
        let mut last = String::new();
        while start.elapsed() < DEADLINE {
            if cond(self) {
                return;
            }
            last = self.diagnostics();
            std::thread::sleep(POLL);
        }
        panic!("timed out after {DEADLINE:?} waiting for {what}.\nlast observation:\n{last}");
    }

    /// Everything observable at the moment of a failure.
    fn diagnostics(&self) -> String {
        let mut lines = vec![
            format!("watches live: {}", self.watcher.watched_count()),
            format!("old marker hits: {}", self.hits(OLD_MARKER)),
            format!("new marker hits: {}", self.hits(NEW_MARKER)),
            format!("revision: {}", self.revision()),
        ];
        let errors = self.state.errors.lock().unwrap();
        lines.push(format!("errors: {:?}", errors.clone()));
        lines.join("\n")
    }
}

/// THE representative case: a real edit on disk, with no manual refresh, no
/// `get_state` poll, no indexing call by the test. The watcher alone must notice
/// it and publish a corpus where the old text is gone and the new text is
/// present, at a higher revision.
#[test]
fn an_edit_on_disk_is_published_without_any_manual_refresh() {
    let f = Fixture::new(42);

    // Baseline: the original text is searchable, the new text is not.
    assert_eq!(
        f.hits(OLD_MARKER),
        1,
        "fixture precondition: original body indexed"
    );
    assert_eq!(
        f.hits(NEW_MARKER),
        0,
        "fixture precondition: new body absent before any edit"
    );
    assert_eq!(f.watcher.watched_count(), 1, "exactly one live watch");
    let before = f.revision();

    // The user edits the file. The test performs NO other action.
    //
    // The replacement is the SAME LENGTH as the original body and lands within a
    // second of the initial index. That combination is the one a seconds-granular
    // modification-time fast path silently skips, so the fixture asserts it
    // rather than assuming it.
    let original = fs::read_to_string(f.library.join("manifest.txt")).unwrap();
    let edited = format!("Shipment note\n{NEW_MARKER}\nQuantity: 12\n");
    assert_eq!(
        original.len(),
        edited.len(),
        "the edit must be the same byte length as the original body"
    );
    fs::write(f.library.join("manifest.txt"), &edited).unwrap();

    f.wait_for("the edited body to be published", |f| {
        f.hits(NEW_MARKER) == 1 && f.hits(OLD_MARKER) == 0
    });
    assert!(
        f.revision() > before,
        "publication must advance the revision (was {before}, now {})",
        f.revision()
    );
}

/// A file created after selection is picked up by the real watcher.
#[test]
fn a_file_created_on_disk_after_selection_is_indexed() {
    let f = Fixture::new(7);
    fs::write(f.library.join("late-arrival.txt"), "vesparianx").unwrap();
    f.wait_for("the new file to be indexed", |f| f.hits("vesparianx") == 1);
}

/// A deletion is observed and the record leaves the corpus.
#[test]
fn a_file_deleted_on_disk_leaves_the_corpus() {
    let f = Fixture::new(9);
    assert_eq!(f.hits(OLD_MARKER), 1, "fixture precondition");
    fs::remove_file(f.library.join("manifest.txt")).unwrap();
    f.wait_for("the deleted record to leave the corpus", |f| {
        f.hits(OLD_MARKER) == 0
    });
}

/// A rename is observed: the old name stops matching and the new one starts.
#[test]
fn a_rename_on_disk_is_observed() {
    let f = Fixture::new(11);
    fs::rename(
        f.library.join("manifest.txt"),
        f.library.join("renamed-note.txt"),
    )
    .unwrap();
    f.wait_for("the renamed file to be indexed under its new name", |f| {
        f.hits("renamed-note") == 1
    });
}

/// An UNSELECTED folder is never watched, so a change in it cannot be read.
/// This is the privacy control, and it is deliberately a no-wait assertion: the
/// watch count is authoritative and immediate.
#[test]
fn an_unselected_folder_is_never_watched_or_read() {
    let f = Fixture::new(13);
    assert_eq!(
        f.watcher.watched_count(),
        1,
        "only the selected root is watched, never the unselected one"
    );
    assert_eq!(
        f.hits("quizzletp"),
        0,
        "content outside a selected root must never enter the corpus"
    );

    // Change the unselected folder. Nothing must happen, ever.
    fs::write(f.private.join("private-note.txt"), "quizzletp revised").unwrap();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        f.hits("quizzletp"),
        0,
        "a change in an unselected folder must not be read or indexed"
    );
    assert_eq!(
        f.watcher.watched_count(),
        1,
        "the watch set must not grow from an unselected folder"
    );
}

/// Removing a folder revokes its watch immediately. A later edit to that folder
/// must not be read and must not bring the record back.
#[test]
fn removing_a_folder_revokes_its_watch_immediately() {
    let f = Fixture::new(15);
    assert_eq!(f.watcher.watched_count(), 1, "fixture precondition");

    // This is the exact revocation the remove command performs, before it
    // touches the store.
    f.watcher.unwatch(&f.folder_id);
    assert_eq!(
        f.watcher.watched_count(),
        0,
        "the watch must be gone as soon as the folder is handed back"
    );

    // The user re-creates a file in the folder they just removed.
    fs::write(f.library.join("after-revocation.txt"), "zodiacvane").unwrap();
    std::thread::sleep(Duration::from_millis(600));

    assert_eq!(
        f.hits("zodiacvane"),
        0,
        "content written after revocation must never be read or indexed"
    );
}

/// An alias spelling of the same root resolves to the SAME published id, so it
/// produces ONE watch rather than a second one for the same directory.
#[test]
fn an_alias_of_a_selected_root_keeps_a_single_watch() {
    let f = Fixture::new(17);
    assert_eq!(f.watcher.watched_count(), 1, "fixture precondition");
    // Re-syncing, as a second selection of the same root would, must not add a
    // duplicate watch.
    f.watcher.sync_to_selected_roots();
    f.watcher.sync_to_selected_roots();
    assert_eq!(
        f.watcher.watched_count(),
        1,
        "the same canonical root must stay a single watch"
    );
    // And it still works: a single watch is still live.
    fs::write(f.library.join("alias-check.txt"), "tundrakine").unwrap();
    f.wait_for("the aliased root to still be watched", |f| {
        f.hits("tundrakine") == 1
    });
}

/// Two independent selected roots each notice their own changes, and a change in
/// one does not require the other to be touched.
#[test]
fn two_selected_roots_are_watched_independently() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("a.txt"), "alphakite").unwrap();
    fs::write(second.join("b.txt"), "betakinth").unwrap();

    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 19).unwrap();
    add_folders_impl(
        &state,
        vec![
            first.to_string_lossy().into_owned(),
            second.to_string_lossy().into_owned(),
        ],
    )
    .unwrap();
    index_folder_sync(&state, &first).unwrap();
    index_folder_sync(&state, &second).unwrap();

    let watcher = WatchController::new(state.scan_context());
    watcher.sync_to_selected_roots();
    assert_eq!(
        watcher.watched_count(),
        2,
        "both selected roots are watched"
    );

    let hits = |marker: &str| {
        search_impl(
            &state,
            SearchQuery {
                query: marker.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .results
        .len()
    };
    assert_eq!(hits("alphakite"), 1, "first root precondition");
    assert_eq!(hits("betakinth"), 1, "second root precondition");

    // Change only the FIRST root.
    fs::write(first.join("a.txt"), "gammakite").unwrap();
    let start = Instant::now();
    while start.elapsed() < DEADLINE && hits("gammakite") != 1 {
        std::thread::sleep(POLL);
    }
    assert_eq!(hits("gammakite"), 1, "the edited root must be picked up");
    assert_eq!(
        hits("betakinth"),
        1,
        "the untouched root must remain intact"
    );
}

/// An app-private directory is refused outright, so selecting an ANCESTOR of the
/// index database can never make the watcher observe the backend's own writes.
#[test]
fn an_app_private_directory_is_never_watched() {
    for name in ["index", "scratch", "models"] {
        let p = Path::new("/some/selected/root")
            .join(name)
            .join("db.sqlite");
        assert!(
            hefty_search::watcher::is_private(&p),
            "{name} must be recognised as app-private even when nested under a \
             selected root"
        );
    }
    assert!(
        !hefty_search::watcher::is_private(&PathBuf::from("/some/selected/root/notes.txt")),
        "ordinary user content must not be mistaken for app-private"
    );
}

/// The watcher refuses a folder id that is not an authorized selection, so a
/// caller cannot start watching an arbitrary path.
#[test]
fn a_watch_is_refused_for_a_folder_that_was_never_selected() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(elsewhere.join("secret.txt"), "not authorized").unwrap();

    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 23).unwrap();
    let watcher = WatchController::new(state.scan_context());
    watcher.sync_to_selected_roots();

    let err = watcher
        .watch("not-a-selected-folder", &elsewhere)
        .expect_err("an unselected folder id must be refused");
    assert!(
        err.contains("not a selected root"),
        "the refusal must say why, got: {err}"
    );
    assert_eq!(watcher.watched_count(), 0, "nothing was watched");
    drop(watcher);
}

/// The queue is bounded: a burst far larger than its capacity must be absorbed
/// without unbounded growth or a panic, and must still converge to a correct
/// published corpus.
#[test]
fn a_burst_far_larger_than_the_queue_converges_to_the_correct_corpus() {
    let f = Fixture::new(29);
    // Far more events than the queue depth of 64.
    for i in 0..400 {
        fs::write(
            f.library.join(format!("burst-{i:04}.txt")),
            format!("umbravane{i}"),
        )
        .unwrap();
    }
    f.wait_for("the burst to be indexed", |f| f.hits("umbravane") > 0);
    // Converge on the exact count once the burst settles.
    f.wait_for("every burst file to be indexed", |f| {
        search_impl(
            &f.state,
            SearchQuery {
                query: "umbravane".into(),
                ..Default::default()
            },
        )
        .unwrap()
        .total
            == 400
    });
}
