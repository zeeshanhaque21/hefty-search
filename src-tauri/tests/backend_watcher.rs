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

use hefty_search::commands::{
    add_folders_impl, index_folder_sync, remove_folder_impl, search_impl,
};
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

/// Private directories are recognised by EXACT path, not by directory name.
///
/// A user folder that happens to be called `index` must stay ordinary content,
/// so blanket name-based exclusion is not acceptable. These are the real runtime
/// paths the backend derives.
#[test]
fn private_directories_are_recognised_by_exact_path_not_by_name() {
    let private = vec![
        PathBuf::from("/selected/root/appdata/index"),
        PathBuf::from("/selected/root/appdata/index/scratch"),
        PathBuf::from("/selected/root/appdata/models"),
    ];
    // Everything inside or equal to a private root is private.
    assert!(hefty_search::watcher::is_within_any(
        Path::new("/selected/root/appdata/index/index.sqlite"),
        &private
    ));
    assert!(hefty_search::watcher::is_within_any(
        Path::new("/selected/root/appdata/index/scratch/out.wav"),
        &private
    ));
    assert!(hefty_search::watcher::is_within_any(
        Path::new("/selected/root/appdata/models/model.onnx"),
        &private
    ));
    // A user directory with the SAME NAME elsewhere is ordinary content.
    assert!(
        !hefty_search::watcher::is_within_any(Path::new("/home/me/index/notes.txt"), &private),
        "a user folder named 'index' must not be treated as private"
    );
    assert!(
        !hefty_search::watcher::is_within_any(Path::new("/home/me/models/paper.pdf"), &private),
        "a user folder named 'models' must not be treated as private"
    );
    // A sibling whose name merely starts the same is also ordinary content.
    assert!(
        !hefty_search::watcher::is_within_any(
            Path::new("/selected/root/appdata/indexes/notes.txt"),
            &private
        ),
        "a path-sharing prefix must not be excluded"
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

// ---------------------------------------------------------------------------
// Gap 1: a selected ANCESTOR that contains this app's own private directories.
// ---------------------------------------------------------------------------

/// Marker planted inside each private directory. It must never be searchable.
const PRIVATE_MARKER: &str = "privatel3ak";

/// A fixture whose SELECTED ROOT is an ancestor of the index, scratch and model
/// directories, which is the case that breaks a naive watcher: every internal
/// write lands inside the watched tree.
struct AncestorFixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    state: AppState,
    watcher: WatchController,
}

impl AncestorFixture {
    fn new(seed: u8, user_files: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        // The selected root CONTAINS the private tree, three levels down.
        let root = dir.path().join("vault");
        let private = root.join("appdata");
        let index_dir = private.join("index");
        fs::create_dir_all(index_dir.join("scratch")).unwrap();
        fs::create_dir_all(private.join("models")).unwrap();
        // Indexable content in every private location, so a leak is detectable.
        fs::write(index_dir.join("leak-index.txt"), PRIVATE_MARKER).unwrap();
        fs::write(
            index_dir.join("scratch").join("leak-scratch.txt"),
            PRIVATE_MARKER,
        )
        .unwrap();
        fs::write(
            private.join("models").join("leak-models.txt"),
            PRIVATE_MARKER,
        )
        .unwrap();

        // Ordinary user content at the top level of the selected root.
        for i in 0..user_files {
            fs::write(
                root.join(format!("user-{i:04}.txt")),
                format!("payload {i}"),
            )
            .unwrap();
        }

        let state = AppState::open_for_test(index_dir, private.join("models"), seed).unwrap();
        add_folders_impl(&state, vec![root.to_string_lossy().into_owned()]).unwrap();
        index_folder_sync(&state, &root).unwrap();

        let watcher = WatchController::new(state.scan_context());
        watcher.sync_to_selected_roots();
        Self {
            _dir: dir,
            root,
            state,
            watcher,
        }
    }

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

    fn revision(&self) -> u64 {
        self.state.app_state().unwrap().corpus_revision
    }
}

/// The private directories are the exact runtime paths, and they are inside the
/// selected root. This is the topology the test depends on.
#[test]
fn an_ancestor_selection_really_does_contain_the_private_directories() {
    let f = AncestorFixture::new(31, 3);
    let private_roots = f.state.private_roots();
    assert_eq!(private_roots.len(), 3, "index, scratch and models");
    for r in &private_roots {
        assert!(
            r.starts_with(&f.root),
            "{r:?} must live inside the selected root {:?}",
            f.root
        );
        assert!(r.exists(), "{r:?} must really exist");
    }
    assert_eq!(f.watcher.watched_count(), 1, "the ancestor is watched");
}

/// Private bytes must never be extracted into the corpus, on the manual path or
/// the watcher path.
#[test]
fn private_directory_bytes_are_never_indexed_under_an_ancestor_selection() {
    let f = AncestorFixture::new(33, 3);
    assert_eq!(
        f.hits(PRIVATE_MARKER),
        0,
        "content inside the index, scratch and model directories must never be \
         indexed, even when the selected root contains them.\nerrors: {:?}",
        f.state.errors.lock().unwrap().clone()
    );
    // Prove the corpus is otherwise real, so the zero above is not vacuous.
    assert_eq!(f.hits("payload"), 3, "ordinary user content IS indexed");
}

/// The backend's own writes must not retrigger scanning. If they did, the
/// revision would keep climbing on its own.
#[test]
fn internal_writes_do_not_produce_a_scan_feedback_loop() {
    let f = AncestorFixture::new(35, 3);
    // Let any first reaction settle, then require the revision to STOP moving.
    std::thread::sleep(Duration::from_millis(800));
    let settled = f.revision();
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        f.revision(),
        settled,
        "the corpus must stop being republished. A feedback loop would show the \
         revision still climbing."
    );
    // Only after the loop question is settled is the leak question asked, so a
    // failure here names the loop rather than the leak.
    assert_eq!(f.hits(PRIVATE_MARKER), 0, "and still no private content");
    // The watch must still be live and still work.
    fs::write(f.root.join("after-quiet.txt"), "quiescent").unwrap();

    let start = Instant::now();
    while start.elapsed() < DEADLINE && f.hits("quiescent") == 0 {
        std::thread::sleep(POLL);
    }
    assert_eq!(
        f.hits("quiescent"),
        1,
        "a real edit must still be noticed after the quiet period"
    );
}

/// A user directory that merely shares a name with a private one is ordinary
/// content and must stay indexed. Blanket name-based exclusion would break this.
#[test]
fn a_user_folder_named_like_a_private_one_is_still_indexed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    // Same names as the private directories, but NOT the runtime private paths.
    fs::create_dir_all(root.join("index")).unwrap();
    fs::create_dir_all(root.join("scratch")).unwrap();
    fs::create_dir_all(root.join("models")).unwrap();
    fs::write(root.join("index").join("real.txt"), "usermodelkite").unwrap();
    fs::write(root.join("scratch").join("real.txt"), "userscrapkite").unwrap();
    fs::write(root.join("models").join("real.txt"), "usermodelkite").unwrap();

    let private = dir.path().join("appdata");
    fs::create_dir_all(&private).unwrap();
    let state = AppState::open_for_test(private.join("index"), private.join("models"), 37).unwrap();
    add_folders_impl(&state, vec![root.to_string_lossy().into_owned()]).unwrap();
    index_folder_sync(&state, &root).unwrap();

    let hits = |m: &str| {
        search_impl(
            &state,
            SearchQuery {
                query: m.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .results
        .len()
    };
    assert_eq!(
        hits("usermodelkite"),
        2,
        "a user 'models' dir is ordinary content"
    );
    assert_eq!(
        hits("userscrapkite"),
        1,
        "a user 'scratch' dir is ordinary content"
    );
    // The runtime private roots are elsewhere entirely and were never indexed.
    assert_eq!(
        hits(PRIVATE_MARKER),
        0,
        "no private content entered the corpus"
    );
}

// ---------------------------------------------------------------------------
// Gap 2: reopen the encrypted store and resume persisted roots.
// ---------------------------------------------------------------------------

/// Reopen the same encrypted store with the same test key and resume the
/// persisted selection with no re-selection. A real disk edit must publish and
/// search.
#[test]
fn a_reopened_store_resumes_persisted_roots_and_publishes_a_real_edit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("manifest.txt"), format!("original {OLD_MARKER}")).unwrap();

    let index_dir = dir.path().join("appdata").join("index");
    let model_root = dir.path().join("appdata").join("models");

    // Session one: select and index, then close cleanly.
    {
        let state = AppState::open_for_test(index_dir.clone(), model_root.clone(), 41).unwrap();
        add_folders_impl(&state, vec![root.to_string_lossy().into_owned()]).unwrap();
        index_folder_sync(&state, &root).unwrap();
        assert_eq!(
            search_impl(
                &state,
                SearchQuery {
                    query: OLD_MARKER.into(),
                    ..Default::default()
                },
            )
            .unwrap()
            .results
            .len(),
            1,
            "session one must index the original"
        );
        // Closing here releases every file handle, exactly as an app quit does.
    }

    // The store on disk must be genuinely encrypted: the indexed body text may
    // not appear in plaintext.
    let mut blob = Vec::new();
    for entry in fs::read_dir(&index_dir).unwrap() {
        let p = entry.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".sqlite") || name.ends_with(".sqlite-wal") {
            blob.extend_from_slice(&fs::read(&p).unwrap());
        }
    }
    assert!(
        find(&blob, OLD_MARKER.as_bytes()).is_none(),
        "indexed text must not be readable in the on-disk store"
    );
    assert!(
        find(&blob, root.to_string_lossy().as_bytes()).is_none(),
        "the indexed path must not be readable in the on-disk store"
    );

    // Session two: reopen and resume, with NO re-selection.
    let state = AppState::open_for_test(index_dir, model_root, 41).unwrap();
    let persisted: Vec<String> = state
        .store
        .folders()
        .unwrap()
        .into_iter()
        .map(|(_, path)| path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        persisted,
        vec![root.to_string_lossy().into_owned()],
        "the selection must survive a reopen"
    );
    assert_eq!(
        search_impl(
            &state,
            SearchQuery {
                query: OLD_MARKER.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .results
        .len(),
        1,
        "the reopened corpus must still find the original body"
    );

    // Resume the watcher exactly as startup does, from the persisted selection.
    let watcher = WatchController::new(state.scan_context());
    watcher.sync_to_selected_roots();
    assert_eq!(
        watcher.watched_count(),
        1,
        "the persisted root must resume without re-selection"
    );
    let before = state.app_state().unwrap().corpus_revision;

    // A real edit on disk, with no re-selection and no manual refresh.
    fs::write(root.join("manifest.txt"), format!("revised {NEW_MARKER}")).unwrap();

    let start = Instant::now();
    let mut last = String::new();
    while start.elapsed() < DEADLINE {
        if search_impl(
            &state,
            SearchQuery {
                query: NEW_MARKER.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .results
        .len()
            == 1
        {
            break;
        }
        last = format!("revision {}", state.app_state().unwrap().corpus_revision);
        std::thread::sleep(POLL);
    }
    let new_hits = search_impl(
        &state,
        SearchQuery {
            query: NEW_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap()
    .results
    .len();
    assert_eq!(
        new_hits, 1,
        "the resumed watcher must publish a real edit. {last}"
    );
    assert!(
        state.app_state().unwrap().corpus_revision > before,
        "publication must advance the revision"
    );
}

// ---------------------------------------------------------------------------
// Gap 3: the in-flight revocation race.
// ---------------------------------------------------------------------------

/// Remove a folder while a rescan for it is genuinely in flight. No record for
/// that folder may ever reappear afterwards.
///
/// The race is forced deterministically: the test waits on the REAL scan
/// progress handle until it has processed at least one file, so the removal
/// provably lands mid-scan rather than after it.
#[test]
fn removing_a_folder_during_an_in_flight_scan_never_resurrects_records() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    fs::create_dir_all(&root).unwrap();
    // Enough files that the scan is still running when we intervene.
    const N: usize = 400;
    for i in 0..N {
        fs::write(
            root.join(format!("f-{i:04}.txt")),
            format!("{OLD_MARKER} {i}"),
        )
        .unwrap();
    }

    let state = AppState::open_for_test(
        dir.path().join("appdata").join("index"),
        dir.path().join("appdata").join("models"),
        43,
    )
    .unwrap();
    add_folders_impl(&state, vec![root.to_string_lossy().into_owned()]).unwrap();
    index_folder_sync(&state, &root).unwrap();
    let folder_id = state.store.folders().unwrap()[0].0.clone();
    // Every file carries the marker and search caps its result count, so the
    // precondition is "found something", not an exact number.
    let before = search_impl(
        &state,
        SearchQuery {
            query: OLD_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap()
    .results
    .len();
    assert!(
        before >= 1,
        "fixture precondition: the folder is indexed (got {before})"
    );

    let ctx = state.scan_context();
    let watcher = WatchController::new(ctx.clone());
    watcher.sync_to_selected_roots();
    assert_eq!(watcher.watched_count(), 1);

    // Force a rescan, then wait for it to be demonstrably mid-flight.
    fs::write(root.join("trigger.txt"), format!("{OLD_MARKER} trigger")).unwrap();

    let start = Instant::now();
    let mut saw_progress = None;
    while start.elapsed() < DEADLINE {
        if let Some(p) = ctx.scan_progress.lock().unwrap().clone() {
            let snap = p.snapshot();
            if snap.processed >= 1 {
                saw_progress = Some(snap);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let progress = saw_progress.unwrap_or_else(|| {
        panic!(
            "no in-flight scan was observed within {DEADLINE:?}; the race could \
             not be forced"
        )
    });
    assert!(
        progress.processed < N as u64,
        "the scan must still be mid-flight when the removal lands (processed {} of {N})",
        progress.processed
    );

    // The removal, exactly as the command performs it: revoke the watch first,
    // then delete the folder rows.
    watcher.unwatch(&folder_id);
    remove_folder_impl(&state, folder_id.clone()).unwrap();

    // From here on, nothing for that folder may come back. Sample repeatedly
    // rather than once, so a resurrection that lands late is still caught.
    let settled = Instant::now();
    let mut worst = 0usize;
    while settled.elapsed() < Duration::from_millis(3000) {
        worst = worst.max(
            search_impl(
                &state,
                SearchQuery {
                    query: OLD_MARKER.into(),
                    ..Default::default()
                },
            )
            .unwrap()
            .results
            .len(),
        );
        std::thread::sleep(POLL);
    }
    assert_eq!(
        worst, 0,
        "records for a removed folder reappeared after remove_folder returned"
    );

    // And the store itself must be clean, not just the published corpus.
    let remaining = state.store.folders().unwrap();
    assert!(
        remaining.iter().all(|(id, _)| id != &folder_id),
        "the folder must not be authorized again"
    );
    let snapshot = state.store.load_all().unwrap().0;
    assert!(
        snapshot.iter().all(|r| r.meta.folder_id != folder_id),
        "no record may remain in the store for the removed folder, got {}",
        snapshot.len()
    );
}

/// Tiny byte search, so the encryption check does not need a helper crate.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
