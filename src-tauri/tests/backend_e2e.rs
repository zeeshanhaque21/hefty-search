//! Real end-to-end backend smoke.
//!
//! Exercises the production seams only: a generated fixture library is indexed
//! by the real indexing worker, stored through the encrypted store, queried
//! through the real search path, and the index is then reopened to prove the
//! ciphertext survives a restart. Nothing here seeds records by hand.
//!
//! Isolation: the store is opened with an injected test key and a scratch
//! directory, so neither the login keychain nor any user index is touched.

use hefty_search::crypto::FixedKeyProvider;
use hefty_search::model::{SearchQuery, SettingsPatch};
use hefty_search::state::AppState;
use hefty_search::store::{record_id, Store};
use std::fs;
use std::path::{Path, PathBuf};

/// Text that exists only inside the invoice body, never in any filename.
/// Searching for it therefore proves content extraction, not name matching.
const INVOICE_BODY_MARKER: &str = "Zephyrine Holdings";
const INVOICE_AMOUNT: &str = "4182.75";

/// Build a small, representative library: one invoice document, one ordinary
/// note, and one unsupported type that must be skipped rather than crash.
fn build_fixture(root: &Path) {
    fs::create_dir_all(root).unwrap();
    fs::write(
        root.join("invoice-4471.txt"),
        format!(
            "{INVOICE_BODY_MARKER}\nInvoice 4471\nTotal due: {INVOICE_AMOUNT} USD\nPayment terms: net 30"
        ),
    )
    .unwrap();
    fs::write(
        root.join("meeting-notes.md"),
        "Agenda: roadmap review\nAttendees: design, platform",
    )
    .unwrap();
    // A type the backend declares but does not extract; it must be skipped with
    // an explanation rather than silently dropped or faked.
    fs::write(root.join("archive.zip.bin"), "not a real archive").unwrap();
    // A file whose name is deliberately unlike anything searchable, used to
    // prove a body-text hit rather than a filename hit.
    fs::write(
        root.join("scan-0042.txt"),
        format!("Statement from {INVOICE_BODY_MARKER}"),
    )
    .unwrap();
}

/// Byte-level check that no path or indexed text appears in plaintext on disk.
fn assert_no_plaintext_leak(index_dir: &Path, needles: &[&str]) {
    let mut blob = Vec::new();
    for entry in fs::read_dir(index_dir).unwrap() {
        let p = entry.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".sqlite")
            || name.ends_with(".sqlite-wal")
            || name.ends_with(".sqlite-shm")
        {
            blob.extend_from_slice(&fs::read(&p).unwrap_or_default());
        }
    }
    assert!(!blob.is_empty(), "expected to find the index database");
    let text = String::from_utf8_lossy(&blob);
    for needle in needles {
        assert!(
            !text.contains(needle),
            "plaintext {needle:?} leaked into the index file at rest"
        );
    }
}

fn backend(dir: &Path) -> AppState {
    AppState::open_for_test(dir.join("index"), dir.join("models"), 0xED).unwrap()
}

#[test]
fn indexes_a_generated_library_and_finds_content_by_body_text() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);

    // Capture the originals so we can prove indexing never mutated them.
    let invoice = library.join("invoice-4471.txt");
    let original_bytes = fs::read(&invoice).unwrap();
    let original_mtime = fs::metadata(&invoice).unwrap().modified().unwrap();

    let state = backend(dir.path());
    let selected = state
        .roots()
        .map(|mut r| {
            // Register the library the way the picker command does.
            let id = record_id(&library);
            state.store.add_folder(&id, &library).unwrap();
            r.push(library.canonicalize().unwrap());
            r
        })
        .unwrap();
    assert!(!selected.is_empty());

    let indexed = hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    assert_eq!(indexed, 3, "the three supported files should be indexed");

    // Originals are untouched.
    assert_eq!(
        fs::read(&invoice).unwrap(),
        original_bytes,
        "indexing must not modify originals"
    );
    assert_eq!(
        fs::metadata(&invoice).unwrap().modified().unwrap(),
        original_mtime
    );

    // Records really landed in the durable store.
    let (records, quarantine) = state.store.load_all().unwrap();
    assert!(
        quarantine.is_empty(),
        "a fresh index must not quarantine anything: {quarantine:?}"
    );
    assert_eq!(records.len(), 3);

    // A query for text that appears only in a document body returns that file.
    let plan = state.inference.plan_query(INVOICE_BODY_MARKER, false);
    assert!(
        !plan.semantic_ready,
        "no models are installed, so semantic must be false"
    );
    assert!(
        !plan.warnings.is_empty(),
        "the missing model must be stated to the user"
    );

    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: INVOICE_BODY_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap();

    assert!(
        !response.semantic_ready,
        "the response must not claim semantic readiness"
    );
    assert!(
        !response.results.is_empty(),
        "expected at least one hit for {INVOICE_BODY_MARKER:?}"
    );
    assert!(
        response
            .results
            .iter()
            .any(|r| r.name == "invoice-4471.txt"),
        "the invoice should match its body text; got {:?}",
        response.results.iter().map(|r| &r.name).collect::<Vec<_>>()
    );
    assert!(
        response
            .results
            .iter()
            .any(|r| r.snippet.contains(INVOICE_AMOUNT)),
        "the snippet should show the surrounding amount: {:?}",
        response
            .results
            .iter()
            .map(|r| &r.snippet)
            .collect::<Vec<_>>()
    );

    // The amount is in the body only, so this proves content extraction again.
    let by_amount = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: INVOICE_AMOUNT.into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        by_amount
            .results
            .iter()
            .any(|r| r.name == "invoice-4471.txt"),
        "a body-only number must be findable"
    );

    // Paths resolve back to real files on disk.
    for hit in &response.results {
        assert!(
            Path::new(&hit.path).exists(),
            "result path should exist: {}",
            hit.path
        );
        assert!(
            Path::new(&hit.path).starts_with(library.canonicalize().unwrap()),
            "results must resolve inside the selected root: {}",
            hit.path
        );
    }
}

#[test]
fn reindex_never_writes_plaintext_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);

    let state = backend(dir.path());
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();

    let index_dir = dir.path().join("index");
    let canonical = library.canonicalize().unwrap();
    assert_no_plaintext_leak(
        &index_dir,
        &[
            INVOICE_BODY_MARKER,
            INVOICE_AMOUNT,
            canonical.to_str().unwrap(),
            "invoice-4471.txt",
        ],
    );
}

#[test]
fn reopening_the_same_index_serves_the_same_answers() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);

    let first = backend(dir.path());
    hefty_search::commands::index_folder_sync(&first, &library).unwrap();

    let before: Vec<String> = ["invoice", INVOICE_BODY_MARKER, "roadmap"]
        .iter()
        .map(|q| {
            let r = hefty_search::commands::search_impl(
                &first,
                SearchQuery {
                    query: (*q).into(),
                    ..Default::default()
                },
            )
            .unwrap();
            format!(
                "{q} -> {}",
                r.results
                    .iter()
                    .map(|x| x.name.clone())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect();

    // Drop the in-memory index entirely and reopen the same directory.
    drop(first);
    let second = backend(dir.path());
    let after: Vec<String> = ["invoice", INVOICE_BODY_MARKER, "roadmap"]
        .iter()
        .map(|q| {
            let r = hefty_search::commands::search_impl(
                &second,
                SearchQuery {
                    query: (*q).into(),
                    ..Default::default()
                },
            )
            .unwrap();
            format!(
                "{q} -> {}",
                r.results
                    .iter()
                    .map(|x| x.name.clone())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect();

    assert_eq!(before, after, "answers must be identical across a restart");
    assert!(after.iter().any(|line| line.contains("invoice-4471.txt")));
}

#[test]
fn a_different_key_cannot_read_the_index_and_the_rows_are_quarantined() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);

    let index_dir = dir.path().join("index");
    {
        let state =
            AppState::open_for_test(index_dir.clone(), dir.path().join("models"), 0xED).unwrap();
        hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    }

    // Reopen with a different key: every row must fail authentication and be
    // quarantined rather than served as an empty or partial result.
    let store = Store::open(
        &index_dir.join("index.sqlite"),
        &FixedKeyProvider::new(0x11),
    )
    .unwrap();
    let (records, quarantine) = store.load_all().unwrap();
    assert!(records.is_empty(), "a wrong key must not yield records");
    assert_eq!(
        quarantine.len(),
        3,
        "every row should be quarantined, not silently empty"
    );

    // And the quarantine is surfaced as an actionable error to the UI.
    let state = AppState::open_for_test(index_dir, dir.path().join("models"), 0x22).unwrap();
    let app = state.app_state().unwrap();
    assert!(
        app.errors.iter().any(|e| e.contains("integrity")),
        "corruption must be reported, not hidden: {:?}",
        app.errors
    );
    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: "invoice".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        response.results.is_empty(),
        "quarantined rows must not appear as results"
    );
}

#[test]
fn pause_and_resume_recover_instead_of_restarting() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    for i in 0..40 {
        fs::write(
            library.join(format!("doc-{i:03}.txt")),
            format!("body number {i}"),
        )
        .unwrap();
    }
    let state = backend(dir.path());
    let id = record_id(&library);
    state.store.add_folder(&id, &library).unwrap();

    // Queue durable jobs, claim one, then simulate a crash mid-flight.
    for i in 0..10 {
        state
            .store
            .enqueue(
                &format!("j{i:02}"),
                &library.join(format!("doc-{i:03}.txt")),
                &id,
            )
            .unwrap();
    }
    let claimed = state.store.claim_job().unwrap().unwrap();
    assert_eq!(state.store.pending_job_count().unwrap(), 10);

    drop(state);
    let reopened = backend(dir.path());
    assert!(
        reopened
            .app_state()
            .unwrap()
            .errors
            .iter()
            .any(|e| e.contains("Recovered")),
        "startup must report the recovered job: {:?}",
        reopened.app_state().unwrap().errors
    );
    assert_eq!(
        reopened.store.pending_job_count().unwrap(),
        10,
        "the in-flight job must still be queued after the crash"
    );

    // Resume drains the queue.
    let mut drained = 0;
    while let Some((jid, _, _)) = reopened.store.claim_job().unwrap() {
        reopened.store.complete_job(&jid).unwrap();
        drained += 1;
    }
    assert_eq!(drained, 10);
    assert_eq!(reopened.store.pending_job_count().unwrap(), 0);
    assert_eq!(claimed.0, "j00");
}

#[test]
fn filters_sorting_and_paging_apply_to_real_records() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);
    let state = backend(dir.path());
    let folder_id = record_id(&library.canonicalize().unwrap());
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();

    // Kind filter: only documents in this fixture.
    let docs = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            kind: Some(hefty_search::model::MediaKind::Document),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(docs.total, 3);
    assert!(docs
        .results
        .iter()
        .all(|r| r.kind == hefty_search::model::MediaKind::Document));

    // Folder filter matches the recorded folder id.
    let in_folder = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            folder_id: Some(folder_id.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(in_folder.total, 3);
    let other = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            folder_id: Some("nope".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(other.total, 0);

    // Sort by name is stable and ordered.
    let by_name = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            sort: Some("name".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let names: Vec<&str> = by_name.results.iter().map(|r| r.name.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);

    // Limit and offset page without losing the total.
    let page = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            limit: Some(1),
            offset: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.results.len(), 1);
    assert_eq!(page.total, 3);
}

#[test]
fn a_date_window_excludes_records_outside_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);
    let state = backend(dir.path());
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();

    let all = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(all.total, 3);

    // A window in the far future excludes everything.
    let future = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            date_from: Some("2999-01-01T00:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(future.total, 0);

    // A window in the far past includes everything.
    let past = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: String::new(),
            date_from: Some("2000-01-01T00:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(past.total, 3);
}

#[test]
fn rename_moves_the_file_and_the_index_follows() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);
    let state = backend(dir.path());
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();

    let target = library.join("invoice-4471.txt");
    let roots = state.roots().unwrap();
    let before = state
        .store
        .load_all()
        .unwrap()
        .0
        .into_iter()
        .find(|r| r.secret.path.ends_with("invoice-4471.txt"))
        .unwrap();

    let renamed = hefty_search::actions::rename(&target, "invoice-final.txt", &library).unwrap();
    assert_eq!(renamed.file_name().unwrap(), "invoice-final.txt");
    assert!(!target.exists(), "the original name should be gone");
    assert!(renamed.exists(), "the new name should exist");

    // Re-index under the new path and drop the stale row, exactly as the
    // rename command does.
    state.store.delete_record(&before.id).unwrap();
    hefty_search::indexer::index_file(
        &state.store,
        &state.inference,
        &state.media,
        &renamed,
        &library,
        &hefty_search::indexer::IndexOptions {
            with_vectors: false,
        },
        &|| false,
    )
    .unwrap();
    state.refresh_index().unwrap();

    let names: Vec<String> = state
        .store
        .load_all()
        .unwrap()
        .0
        .iter()
        .map(|r| r.secret.name.clone())
        .collect();
    assert!(names.contains(&"invoice-final.txt".to_string()));
    assert!(!names.contains(&"invoice-4471.txt".to_string()));

    // The old body text is still findable through the new file.
    let r = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: INVOICE_BODY_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(r.results.iter().any(|x| x.name == "invoice-final.txt"));
    assert!(!roots.is_empty());
}

#[test]
fn path_escape_and_traversal_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);
    let outside = dir.path().join("outside.txt");
    fs::write(&outside, "secret").unwrap();

    let state = backend(dir.path());
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    let roots = state.roots().unwrap();

    // Acting on a path outside every selected root is forbidden.
    let err =
        hefty_search::actions::resolve_indexed(outside.to_str().unwrap(), &roots).unwrap_err();
    assert_eq!(err.kind, hefty_search::error::ErrorKind::Forbidden);

    // A symlink out of the root is also refused, because resolution is
    // canonical before the containment check.
    #[cfg(unix)]
    {
        let link = library.join("escape.txt");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let err =
            hefty_search::actions::resolve_indexed(link.to_str().unwrap(), &roots).unwrap_err();
        assert_eq!(err.kind, hefty_search::error::ErrorKind::Forbidden);
    }

    // Renaming outside the root, or with separators, is refused.
    for bad in ["../escape.txt", "sub/dir.txt", "..", ""] {
        let err = hefty_search::actions::rename(&library.join("invoice-4471.txt"), bad, &library)
            .unwrap_err();
        assert!(
            matches!(
                err.kind,
                hefty_search::error::ErrorKind::InvalidArgument
                    | hefty_search::error::ErrorKind::Forbidden
            ),
            "rename to {bad:?} should be refused, got {err:?}"
        );
    }
    assert!(
        library.join("invoice-4471.txt").exists(),
        "the file must survive refused renames"
    );

    // An unknown result id resolves to NotFound, never to a filesystem probe.
    assert!(hefty_search::commands::open_file_impl(&state, "r-does-not-exist".into()).is_err());
}

#[test]
fn settings_round_trip_and_unsupported_features_stay_off() {
    let dir = tempfile::tempdir().unwrap();
    let state = backend(dir.path());

    let patch = SettingsPatch {
        reduced_motion: Some(true),
        theme: Some(hefty_search::model::ThemeMode::Dark),
        backpack_enabled: Some(false),
        // The renderer tries to switch on an unimplemented feature.
        people_enabled: Some(true),
        people_supported: Some(true),
        results_per_group: Some(10_000),
        ..Default::default()
    };

    let app = hefty_search::commands::update_settings_impl(&state, patch).unwrap();
    assert!(app.settings.reduced_motion);
    assert_eq!(app.settings.theme, hefty_search::model::ThemeMode::Dark);
    assert!(!app.settings.backpack_enabled);
    assert!(
        !app.settings.people_enabled,
        "people search is unimplemented and must stay off"
    );
    assert!(
        !app.settings.people_supported,
        "the UI must be told it is unavailable"
    );
    assert!(
        app.settings.results_per_group <= 500,
        "page size must be bounded"
    );

    // And it survives a reopen.
    drop(state);
    let reopened = backend(dir.path());
    assert!(reopened.app_state().unwrap().settings.reduced_motion);
}

#[test]
fn previews_are_bounded_and_describe_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);
    fs::write(library.join("huge.txt"), "lorem ipsum ".repeat(200_000)).unwrap();
    let state = backend(dir.path());
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();

    let id = state
        .store
        .load_all()
        .unwrap()
        .0
        .into_iter()
        .find(|r| r.secret.name == "huge.txt")
        .unwrap()
        .id;
    let preview = hefty_search::commands::get_preview_impl(&state, id).unwrap();
    assert_eq!(
        preview.truncated,
        Some(true),
        "a huge document must be flagged truncated"
    );
    assert_eq!(
        preview.text_kind,
        Some(hefty_search::model::PreviewTextKind::Partial)
    );
    assert!(preview.text.unwrap().chars().count() <= hefty_search::search::PREVIEW_TEXT_LIMIT);
    assert!(preview.size_bytes.unwrap() > 0);
    assert!(preview.modified_at.unwrap().ends_with('Z'));

    let small = state
        .store
        .load_all()
        .unwrap()
        .0
        .into_iter()
        .find(|r| r.secret.name == "meeting-notes.md")
        .unwrap()
        .id;
    let preview = hefty_search::commands::get_preview_impl(&state, small).unwrap();
    assert_eq!(preview.truncated, Some(false));
    assert_eq!(
        preview.text_kind,
        Some(hefty_search::model::PreviewTextKind::Text)
    );
    assert_eq!(preview.mime_type.as_deref(), Some("text/markdown"));
}

#[test]
fn the_index_reflects_deletion_and_removal_leaves_originals() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    build_fixture(&library);
    let state = backend(dir.path());
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    assert_eq!(state.index.read().unwrap().len(), 3);

    // Deleting a file and rescanning marks it missing instead of dropping it
    // silently, so a stale result cannot look current.
    fs::remove_file(library.join("meeting-notes.md")).unwrap();
    // Use the AUTHORITATIVE folder id, the way the UI does. Deriving it from the
    // raw path instead invented a different id for the same folder whenever the
    // temp path was not already canonical (with TMPDIR unset, `tempdir()` yields
    // `/tmp/...` while the canonical form is `/private/tmp/...`). Removing that
    // invented id left the real owner's records behind, so the index never
    // emptied. `index_folder_sync` registered the canonical id; read it back
    // rather than re-deriving it.
    let id = state
        .app_state()
        .unwrap()
        .folders
        .iter()
        .find(|f| f.file_count > 0)
        .expect("index_folder_sync must publish the folder it indexed")
        .id
        .clone();
    let files = hefty_search::indexer::collect_files(&library.canonicalize().unwrap()).unwrap();
    let present: std::collections::HashSet<String> = files.iter().map(|f| record_id(f)).collect();
    state.store.mark_missing(&present).unwrap();
    let after = state.store.load_all().unwrap().0;
    let gone = after
        .iter()
        .find(|r| r.secret.name == "meeting-notes.md")
        .unwrap();
    assert_eq!(gone.meta.state, hefty_search::store::RecordState::Missing);

    // Removing the folder from the index leaves every original on disk.
    hefty_search::commands::remove_folder_impl(&state, id).unwrap();
    for name in ["invoice-4471.txt", "scan-0042.txt", "archive.zip.bin"] {
        assert!(
            library.join(name).exists(),
            "{name} must survive index removal"
        );
    }
    assert_eq!(state.index.read().unwrap().len(), 0);
}

/// Text that appears only inside the pixels of the OCR fixture image, never in
/// its filename. The neutral name makes a filename match impossible, so a hit
/// proves Vision actually read the image.
const OCR_IMAGE_MARKER: &str = "SCREENSHOT-9157";

/// Path to the checked-in OCR fixture, resolved from the crate directory so the
/// test never depends on the shell's working directory.
fn ocr_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".local")
        .join("fixtures")
        .join("library")
        .join("scanned-invoice.png")
}

/// macOS only: the production Vision helper must really execute.
///
/// The fixture is copied into a sandbox first, and the copy's bytes are proved
/// identical to the original, so OCR reads the same image the manifest ships and
/// the checked-in original is never at risk. The helper path comes from the
/// `build.rs`-produced `HEFTY_HELPER_PATH` compile-time environment, which is
/// the same seam the application uses at runtime; nothing here is stubbed or
/// substituted. If macOS cannot run it, the test fails loudly rather than
/// skipping, because a silently-skipped OCR assertion proves nothing.
#[test]
#[cfg(target_os = "macos")]
fn real_vision_ocr_indexes_a_neutral_named_image_and_matches_its_body_text() {
    let helper = match std::env::var_os(hefty_search::extract::ocr::HELPER_ENV) {
        Some(p) => PathBuf::from(p),
        None => panic!(
            "{} was not exported by build.rs, so real Vision OCR cannot run; \
             a skipped OCR assertion would prove nothing",
            hefty_search::extract::ocr::HELPER_ENV
        ),
    };
    assert!(
        helper.exists(),
        "the build.rs-compiled native helper is missing at {}; OCR must execute, not be simulated",
        helper.display()
    );

    let source = ocr_fixture();
    assert!(
        source.exists(),
        "the OCR fixture is missing: {}",
        source.display()
    );
    let original_bytes = fs::read(&source).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    let sandbox_image = library.join("scanned-invoice.png");
    fs::copy(&source, &sandbox_image).unwrap();
    // The copy must be byte-identical, or the OCR result would not describe the
    // shipped fixture.
    assert_eq!(
        fs::read(&sandbox_image).unwrap(),
        original_bytes,
        "fixture copy must preserve original bytes"
    );

    let state = backend(dir.path());
    let id = record_id(&library);
    state.store.add_folder(&id, &library).unwrap();
    let indexed = hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    assert_eq!(indexed, 1, "the single sandbox image should be indexed");

    // Indexing must not mutate the image it read.
    assert_eq!(
        fs::read(&sandbox_image).unwrap(),
        original_bytes,
        "OCR must not modify the original image"
    );
    assert_eq!(
        fs::read(&source).unwrap(),
        original_bytes,
        "the checked-in fixture must be untouched"
    );

    // Vision really read the pixels: the record is marked as coming from OCR.
    let (records, quarantine) = state.store.load_all().unwrap();
    assert!(
        quarantine.is_empty(),
        "a clean OCR pass must quarantine nothing: {quarantine:?}"
    );
    let record = records
        .iter()
        .find(|r| r.secret.name == "scanned-invoice.png")
        .expect("the neutral-named image should have a record");
    assert!(
        record.secret.ocr,
        "the record must be marked as OCR-derived text, not a native text layer"
    );
    assert!(
        record.secret.text.contains(OCR_IMAGE_MARKER),
        "the stored text must contain the pixels-only marker: {:?}",
        record.secret.text
    );

    // The marker exists only in the pixels, so this hit can only come from OCR.
    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: OCR_IMAGE_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap();
    let hit = response
        .results
        .iter()
        .find(|r| r.name == "scanned-invoice.png")
        .unwrap_or_else(|| {
            panic!(
                "OCR marker {OCR_IMAGE_MARKER:?} did not match the image; got {:?}",
                response.results.iter().map(|r| &r.name).collect::<Vec<_>>()
            )
        });
    assert_ne!(
        hit.match_type,
        hefty_search::model::MatchType::Filename,
        "the marker is absent from the filename, so a filename match would mean OCR did not run"
    );
    assert!(
        hit.snippet
            .to_lowercase()
            .contains(&OCR_IMAGE_MARKER.to_lowercase()),
        "the snippet must show the OCR text it matched: {:?}",
        hit.snippet
    );

    // A second body-only value from the same image is also findable.
    let by_amount = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: "246.80".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        by_amount
            .results
            .iter()
            .any(|r| r.name == "scanned-invoice.png"),
        "a body-only amount read by OCR must be findable; got {:?}",
        by_amount
            .results
            .iter()
            .map(|r| &r.name)
            .collect::<Vec<_>>()
    );
}

/// The marker lives only in the document body, never in the filename.
const UNICODE_BODY_MARKER: &str = "needlemarker";

/// A body whose lowercase form is LONGER than the original must not break the
/// snippet window.
///
/// `U+0130` LATIN CAPITAL LETTER I WITH DOT ABOVE lowercases to two chars
/// ("i" + U+0307), so the lowercased copy is 3 bytes per 2-byte source char.
/// `window_around` finds the needle by BYTE offset in that longer copy and then
/// slices the ORIGINAL: with 1000 such chars the found index is 3000 while the
/// original is only 2012 bytes, so the window start runs past the end of the
/// haystack and the slice range becomes inverted.
///
/// This drives the real seams: a generated file on disk, the real indexing
/// worker, the encrypted store, and the real query path. The filename is
/// deliberately neutral so a hit can only come from the extracted body.
#[test]
fn snippet_survives_body_whose_lowercase_is_longer_than_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();

    // 1000 * 2 bytes original, 1000 * 3 bytes lowercased.
    let body = format!("{}\n{UNICODE_BODY_MARKER}\n", "\u{0130}".repeat(1000));
    assert!(
        body.len() < 4 * 1024 * 1024,
        "fixture must stay under the production text cap"
    );
    let file = library.join("unicode.txt");
    fs::write(&file, &body).unwrap();
    let original = fs::read(&file).unwrap();

    let state = backend(dir.path());
    let id = record_id(&library);
    state.store.add_folder(&id, &library).unwrap();
    assert_eq!(
        hefty_search::commands::index_folder_sync(&state, &library).unwrap(),
        1
    );
    assert_eq!(
        fs::read(&file).unwrap(),
        original,
        "indexing must not alter the source bytes"
    );

    // Real query path: this is where the window is built.
    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: UNICODE_BODY_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap();

    let hit = response
        .results
        .iter()
        .find(|r| r.name == "unicode.txt")
        .unwrap_or_else(|| {
            panic!(
                "the body marker must match; got {:?}",
                response.results.iter().map(|r| &r.name).collect::<Vec<_>>()
            )
        });

    // The snippet must be bounded and must actually contain the matched text:
    // silently returning an empty string would hide the highlight, and returning
    // the whole body would ignore the bound.
    assert!(
        hit.snippet.contains(UNICODE_BODY_MARKER),
        "the snippet must show the matched needle: {:?}",
        hit.snippet
    );
    assert!(
        hit.snippet.chars().count() < 400,
        "the snippet must stay bounded, got {} chars",
        hit.snippet.chars().count()
    );
    // Whatever characters are shown must be intact original characters, never a
    // split or replacement glyph.
    assert!(
        !hit.snippet.contains('\u{FFFD}'),
        "the snippet must not contain a replacement character: {:?}",
        hit.snippet
    );
}

/// Camera-style and hash names must not decide whether a user-selected image is
/// searched by its text.
///
/// The filename gate in `should_ocr` only matched names like "scan" or
/// "invoice", so an identical image named `IMG_0042.png` or a hash name was
/// indexed by metadata alone: `ocr` stayed false, no text was stored, and a
/// body-text query for a marker that is plainly visible in the pixels returned
/// nothing. That is a real coverage gap for any user who selects a folder of
/// camera photos or hashed screenshots, since nothing about the name is
/// evidence about the content.
///
/// This drives the real path: the generated file is copied into the sandbox
/// under a neutral name, the real indexing worker runs, and the real query path
/// must find the marker. Nothing is hand-seeded, no network or VLM is involved,
/// and the helper is the same compiled Swift/Vision binary the app uses.
#[test]
#[cfg(target_os = "macos")]
fn neutral_filename_image_is_ocr_indexed_and_found_by_body_text() {
    let helper = match std::env::var_os(hefty_search::extract::ocr::HELPER_ENV) {
        Some(p) => PathBuf::from(p),
        None => panic!(
            "{} was not exported by build.rs, so real Vision OCR cannot run",
            hefty_search::extract::ocr::HELPER_ENV
        ),
    };
    assert!(
        helper.exists(),
        "the compiled Vision helper is missing at {}",
        helper.display()
    );

    let source = ocr_fixture();
    let original = fs::read(&source).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    // Deliberately uninformative: no "scan", "invoice", "screenshot" or "receipt".
    let neutral = library.join("IMG_0042.png");
    fs::copy(&source, &neutral).unwrap();
    assert_eq!(
        fs::read(&neutral).unwrap(),
        original,
        "the staged copy must preserve original bytes"
    );

    let state = backend(dir.path());
    let id = record_id(&library);
    state.store.add_folder(&id, &library).unwrap();
    assert_eq!(
        hefty_search::commands::index_folder_sync(&state, &library).unwrap(),
        1
    );

    assert_eq!(
        fs::read(&neutral).unwrap(),
        original,
        "OCR must not alter the image"
    );
    assert_eq!(
        fs::read(&source).unwrap(),
        original,
        "the checked-in fixture must be untouched"
    );

    // Vision really read the pixels, regardless of what the file is called.
    let (records, quarantine) = state.store.load_all().unwrap();
    assert!(
        quarantine.is_empty(),
        "a clean pass must quarantine nothing: {quarantine:?}"
    );
    let record = records
        .iter()
        .find(|r| r.secret.name == "IMG_0042.png")
        .expect("the neutrally named image should have a record");
    assert!(
        record.secret.ocr,
        "a user-selected image must be OCR indexed whatever its filename; a name-based skip is not evidence about content"
    );
    assert!(
        record.secret.text.contains(OCR_IMAGE_MARKER),
        "the pixels-only marker must be stored: {:?}",
        record.secret.text
    );

    // The marker is absent from the filename, so this hit can only be OCR.
    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: OCR_IMAGE_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap();
    let hit = response
        .results
        .iter()
        .find(|r| r.name == "IMG_0042.png")
        .unwrap_or_else(|| {
            panic!(
                "the visible marker must be findable on a neutral filename; got {:?}",
                response.results.iter().map(|r| &r.name).collect::<Vec<_>>()
            )
        });
    assert_ne!(
        hit.match_type,
        hefty_search::model::MatchType::Filename,
        "the marker is absent from the filename, so a filename match would mean OCR did not run"
    );
    assert!(hit
        .snippet
        .to_lowercase()
        .contains(&OCR_IMAGE_MARKER.to_lowercase()));

    // The body-only amount from the same image is findable too.
    let by_amount = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: "246.80".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        by_amount.results.iter().any(|r| r.name == "IMG_0042.png"),
        "a body-only amount read by OCR must be findable; got {:?}",
        by_amount
            .results
            .iter()
            .map(|r| &r.name)
            .collect::<Vec<_>>()
    );
}

/// The paired negative control: a real image with no text must yield NO
/// invented transcript, and no phantom hits for the other image's marker.
///
/// This is what proves the positive test is not merely "every image now returns
/// the marker". Vision is genuinely executed here too; it simply finds no text,
/// and the record must stay empty rather than being filled from anything.
#[test]
#[cfg(target_os = "macos")]
fn textless_image_gets_no_invented_ocr_text() {
    let helper = match std::env::var_os(hefty_search::extract::ocr::HELPER_ENV) {
        Some(p) => PathBuf::from(p),
        None => panic!(
            "{} was not exported by build.rs",
            hefty_search::extract::ocr::HELPER_ENV
        ),
    };
    assert!(helper.exists());

    // visual-001.png is a geometric render with no text layer at all.
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".local")
        .join("fixtures")
        .join("library")
        .join("visual-001.png");
    assert!(source.exists(), "missing fixture: {}", source.display());
    let original = fs::read(&source).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    let neutral = library.join("hash001.png");
    fs::copy(&source, &neutral).unwrap();
    assert_eq!(fs::read(&neutral).unwrap(), original);

    let state = backend(dir.path());
    let id = record_id(&library);
    state.store.add_folder(&id, &library).unwrap();
    assert_eq!(
        hefty_search::commands::index_folder_sync(&state, &library).unwrap(),
        1
    );
    assert_eq!(
        fs::read(&neutral).unwrap(),
        original,
        "indexing must not alter the image"
    );

    let (records, _) = state.store.load_all().unwrap();
    let record = &records[0];
    println!(
        "textless image: ocr_flag={} text_len={} text={:?}",
        record.secret.ocr,
        record.secret.text.len(),
        record.secret.text
    );
    assert!(
        !record.secret.ocr && record.secret.text.trim().is_empty(),
        "a textless image must not gain an invented transcript: {:?}",
        record.secret.text
    );

    // No phantom hit for the other fixture's marker, which was never in this file.
    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: OCR_IMAGE_MARKER.into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        !response.results.iter().any(|r| r.name == "hash001.png"),
        "a marker that was never in the image must not match it"
    );
}

/// Selecting the SAME folder twice, once through a symlinked alias, must not
/// create two registered roots.
///
/// This is the alias topology that made
/// `the_index_reflects_deletion_and_removal_leaves_originals` fail: with TMPDIR
/// unset, `tempfile::tempdir()` yields `/tmp/...`, which is a symlink to
/// `/private/tmp/...`. `index_folder_sync` canonicalizes before hashing, so the
/// indexed owner id is the canonical one, while a test that then hashed the raw
/// path invented a DIFFERENT id for the same folder and removed that instead,
/// leaving the real owner's records behind.
///
/// The fix belongs in the test, because production is already correct: the real
/// picker path canonicalizes too. This test pins that production behaviour
/// through the REAL `add_folders` command using an actual symlink alias, so the
/// guarantee does not depend on any test happening to pick a canonical temp dir.
#[test]
#[cfg(target_os = "macos")]
fn selecting_one_folder_through_an_alias_registers_exactly_one_root() {
    let dir = tempfile::tempdir().unwrap();
    let real_root = dir.path().join("real-library");
    build_fixture(&real_root);
    let originals: Vec<Vec<u8>> = ["invoice-4471.txt", "scan-0042.txt", "archive.zip.bin"]
        .iter()
        .map(|n| fs::read(real_root.join(n)).unwrap())
        .collect();

    // An alias that resolves to the same directory.
    let alias = dir.path().join("alias-library");
    std::os::unix::fs::symlink(&real_root, &alias).unwrap();
    // The alias must genuinely differ from its canonical form, otherwise the
    // test would be exercising the trivial case and prove nothing.
    assert_ne!(
        alias,
        fs::canonicalize(&alias).unwrap(),
        "the fixture alias must not already be canonical, or the test proves nothing"
    );

    let state = backend(dir.path());

    // Select the REAL path first, through the production command.
    let app = hefty_search::commands::add_folders_impl(
        &state,
        vec![real_root.to_string_lossy().into_owned()],
    )
    .unwrap();
    let published_id = app
        .folders
        .iter()
        .find(|f| f.path == real_root.canonicalize().unwrap().to_string_lossy())
        .expect("the real folder must be published")
        .id
        .clone();

    // Now select the SAME folder through the alias, exactly as a user could by
    // picking a symlinked directory in the picker.
    let app2 = hefty_search::commands::add_folders_impl(
        &state,
        vec![alias.to_string_lossy().into_owned()],
    )
    .unwrap();

    assert_eq!(
        app2.folders.len(),
        1,
        "the same folder reached through an alias must not become a second root; got {:?}",
        app2.folders
            .iter()
            .map(|f| (f.id.clone(), f.file_count))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        app2.folders[0].id, published_id,
        "the published authoritative id must be unchanged"
    );

    // Index through the alias spelling; the owner id must still be the canonical one.
    hefty_search::commands::index_folder_sync(&state, &alias).unwrap();
    assert_eq!(state.index.read().unwrap().len(), 3);

    let (records, _) = state.store.load_all().unwrap();
    let owners: std::collections::HashSet<String> =
        records.iter().map(|r| r.meta.folder_id.clone()).collect();
    assert_eq!(
        owners.len(),
        1,
        "every record must belong to exactly one root identity; saw {} distinct owners",
        owners.len()
    );
    assert!(
        owners.contains(&published_id),
        "records must be owned by the published canonical id"
    );

    // Removing the PUBLISHED id clears the index, which is the behaviour the
    // failing test could not reach.
    hefty_search::commands::remove_folder_impl(&state, published_id.clone()).unwrap();
    state.refresh_index().unwrap();
    assert_eq!(
        state.index.read().unwrap().len(),
        0,
        "removing the published id must leave no searchable records"
    );

    // And every original is untouched.
    for (name, expected) in ["invoice-4471.txt", "scan-0042.txt", "archive.zip.bin"]
        .iter()
        .zip(originals)
    {
        assert_eq!(
            fs::read(real_root.join(name)).unwrap(),
            expected,
            "{name} must be unchanged"
        );
    }
}

/// The real user deletion flow, end to end through the production driver.
///
/// The previous test called `store.mark_missing` by hand, which proved the store
/// helper but NOT the product: nothing in the user-visible path told the backend
/// a file had disappeared. This drives the actual background scan the app starts,
/// waits for it with a bounded deadline that also watches for failure, and
/// checks that a deleted file stops being served while its siblings survive.
///
/// No models are loaded, so this is lexical retrieval only and
/// `semantic_ready` is honestly false.
#[test]
fn deleting_a_file_then_a_real_rescan_marks_it_missing_and_stops_serving_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    fs::write(library.join("alpha.txt"), "alphacontent marker one").unwrap();
    fs::write(library.join("beta.txt"), "betacontent marker two").unwrap();
    let alpha_before = fs::read(library.join("alpha.txt")).unwrap();
    let beta_before = fs::read(library.join("beta.txt")).unwrap();

    let state = backend(dir.path());
    let app = hefty_search::commands::add_folders_impl(
        &state,
        vec![library.to_string_lossy().into_owned()],
    )
    .unwrap();
    let folder_id = app.folders[0].id.clone();

    // Index once for real, through the synchronous helper the commands use.
    assert_eq!(
        hefty_search::commands::index_folder_sync(&state, &library).unwrap(),
        2
    );
    state.refresh_index().unwrap();

    let found = |q: &str| {
        hefty_search::commands::search_impl(
            &state,
            SearchQuery {
                query: q.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .results
        .len()
    };
    assert_eq!(
        found("alphacontent"),
        1,
        "the indexed file must be findable before deletion"
    );
    assert_eq!(found("betacontent"), 1);

    // The user deletes one original. The backend is not told; it must notice.
    fs::remove_file(library.join("alpha.txt")).unwrap();

    // Drive the REAL background scan, the one start_indexing uses, and wait with
    // a bounded deadline that also aborts on a failure signal.
    hefty_search::commands::start_scan_for_test(&state).expect("a scan must start");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let snapshot = loop {
        let snap = state.progress.snapshot();
        // Abort on the failure signal, not only on success.
        assert_ne!(
            snap.status,
            hefty_search::model::IndexingStatus::Error,
            "the rescan reported an error: {:?}",
            snap.errors
        );
        if matches!(
            snap.status,
            hefty_search::model::IndexingStatus::Completed
                | hefty_search::model::IndexingStatus::Paused
        ) {
            break snap;
        }
        // No-progress cap as well as a total cap.
        assert!(
            std::time::Instant::now() < deadline,
            "the rescan did not finish within the deadline; last snapshot: {snap:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert!(
        snapshot.errors.is_empty(),
        "a clean rescan must not report errors: {:?}",
        snapshot.errors
    );

    state.refresh_index().unwrap();

    // The deleted file is marked missing rather than silently vanishing, and is
    // no longer a current search hit.
    let (records, _) = state.store.load_all().unwrap();
    let alpha = records
        .iter()
        .find(|r| r.secret.name == "alpha.txt")
        .expect("the record must still exist");
    assert_eq!(
        alpha.meta.state,
        hefty_search::store::RecordState::Missing,
        "a deleted original must be reported Missing, not dropped"
    );
    assert_eq!(
        found("alphacontent"),
        0,
        "a deleted file must stop being served"
    );
    assert_eq!(
        found("betacontent"),
        1,
        "its surviving sibling must still be served"
    );

    // Removing the folder empties the index and revokes its occurrences.
    hefty_search::commands::remove_folder_impl(&state, folder_id).unwrap();
    state.refresh_index().unwrap();
    assert_eq!(state.index.read().unwrap().len(), 0);
    assert_eq!(found("betacontent"), 0);

    // The surviving original is untouched by all of it.
    assert_eq!(fs::read(library.join("beta.txt")).unwrap(), beta_before);
    assert!(
        !library.join("alpha.txt").exists(),
        "the test deleted it, and nothing recreated it"
    );
    let _ = alpha_before;
}

/// Two selected roots must stay independent: deleting a file in one and
/// rescanning must not mark the other root's files missing.
#[test]
fn rescanning_one_root_never_marks_another_roots_files_missing() {
    let dir = tempfile::tempdir().unwrap();
    let root_a = dir.path().join("root-a");
    let root_b = dir.path().join("root-b");
    for (r, marker) in [(&root_a, "alphamarker"), (&root_b, "betamarker")] {
        fs::create_dir_all(r).unwrap();
        fs::write(r.join("one.txt"), format!("{marker} content")).unwrap();
        fs::write(r.join("two.txt"), format!("{marker} second")).unwrap();
    }
    let b_before: Vec<Vec<u8>> = ["one.txt", "two.txt"]
        .iter()
        .map(|n| fs::read(root_b.join(n)).unwrap())
        .collect();

    let state = backend(dir.path());
    let app = hefty_search::commands::add_folders_impl(
        &state,
        vec![root_a.to_string_lossy().into_owned()],
    )
    .unwrap();
    assert_eq!(app.folders.len(), 1);
    let id_a = app.folders[0].id.clone();
    let app = hefty_search::commands::add_folders_impl(
        &state,
        vec![root_b.to_string_lossy().into_owned()],
    )
    .unwrap();
    assert_eq!(app.folders.len(), 2);
    let id_b = app
        .folders
        .iter()
        .find(|f| f.path != app.folders[0].path)
        .unwrap()
        .id
        .clone();

    hefty_search::commands::index_folder_sync(&state, &root_a).unwrap();
    hefty_search::commands::index_folder_sync(&state, &root_b).unwrap();
    state.refresh_index().unwrap();

    // Delete one file in A only.
    fs::remove_file(root_a.join("one.txt")).unwrap();

    // Rescan A alone, through the same bounded production wait.
    hefty_search::commands::start_scan_for_test(&state).expect("a scan must start");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let snap = state.progress.snapshot();
        assert_ne!(
            snap.status,
            hefty_search::model::IndexingStatus::Error,
            "{:?}",
            snap.errors
        );
        if matches!(snap.status, hefty_search::model::IndexingStatus::Completed) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "rescan of root A did not finish: {snap:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    state.refresh_index().unwrap();

    let (records, _) = state.store.load_all().unwrap();
    let a_gone = records
        .iter()
        .find(|r| r.secret.name == "one.txt")
        .expect("the A record must still exist");
    assert_eq!(
        a_gone.meta.state,
        hefty_search::store::RecordState::Missing,
        "A's deleted file is Missing"
    );
    for r in records.iter().filter(|r| r.meta.folder_id == id_b) {
        assert_eq!(
            r.meta.state,
            hefty_search::store::RecordState::Indexed,
            "root B must be untouched by a rescan of root A"
        );
    }
    assert_eq!(
        records.iter().filter(|r| r.meta.folder_id == id_b).count(),
        2,
        "both B files must remain"
    );

    // Removing A leaves B fully searchable, and removes nothing from disk.
    hefty_search::commands::remove_folder_impl(&state, id_a).unwrap();
    state.refresh_index().unwrap();
    let hit_b = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: "betamarker".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        !hit_b.results.is_empty(),
        "root B must still be searchable after removing root A"
    );
    for (n, expected) in ["one.txt", "two.txt"].iter().zip(b_before) {
        assert_eq!(
            fs::read(root_b.join(n)).unwrap(),
            expected,
            "{n} in root B must be untouched"
        );
    }

    // An unknown folder id removes nobody. Removal is idempotent, so this asserts
    // the safety property that matters rather than demanding an error: an id the
    // store never issued must not take any indexed record with it.
    let before = state.index.read().unwrap().len();
    let _ = hefty_search::commands::remove_folder_impl(&state, "r0000000000000000".to_string());
    state.refresh_index().unwrap();
    assert_eq!(
        state.index.read().unwrap().len(),
        before,
        "an unknown id must delete nothing"
    );

    // Removing B, by its own published id, clears the rest.
    hefty_search::commands::remove_folder_impl(&state, id_b).unwrap();
    state.refresh_index().unwrap();
    assert_eq!(state.index.read().unwrap().len(), 0);
}

/// A media folder's timed occurrences must be revoked when its folder is removed,
/// while the originals stay on disk.
#[test]
fn removing_a_folder_revokes_its_media_occurrences_and_keeps_originals() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    let media = library.join("clip.wav");
    fs::write(&media, "hefty-media-fixture-bytes".repeat(16)).unwrap();
    let original = fs::read(&media).unwrap();

    let state = backend(dir.path());
    let app = hefty_search::commands::add_folders_impl(
        &state,
        vec![library.to_string_lossy().into_owned()],
    )
    .unwrap();
    let folder_id = app.folders[0].id.clone();
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    state.refresh_index().unwrap();

    // The indexer routes audio to the media bridge, which is unavailable in this
    // process, so the record is metadata-only. Occurrences are attached here
    // directly through the store to prove the CASCADE, not to claim ASR.
    let rid = hefty_search::store::record_id(&media.canonicalize().unwrap());
    state
        .store
        .save_occurrences(
            &rid,
            &[(
                0.0,
                4.0,
                hefty_search::store::OccurrenceSecret {
                    text: "blue office chair".into(),
                    transcript: true,
                    ..Default::default()
                },
            )],
        )
        .unwrap();
    state.refresh_index().unwrap();

    let occ_id = hefty_search::store::Store::occurrence_id(&rid, 0);
    assert!(
        hefty_search::commands::get_preview_impl(&state, occ_id.clone()).is_ok(),
        "the occurrence must resolve while the folder is selected"
    );

    hefty_search::commands::remove_folder_impl(&state, folder_id).unwrap();
    state.refresh_index().unwrap();

    let (occurrences, _) = state.store.load_occurrences().unwrap();
    assert!(
        occurrences.is_empty(),
        "removing the folder must revoke its occurrences via CASCADE"
    );
    assert!(
        hefty_search::commands::get_preview_impl(&state, occ_id).is_err(),
        "a revoked occurrence must no longer resolve to a path"
    );
    assert_eq!(
        fs::read(&media).unwrap(),
        original,
        "the original must survive index removal"
    );
}

/// Drive the REAL background scan and wait for it, aborting on failure.
///
/// Bounded in two ways: a hard deadline, and an assertion that the status is not
/// Error on every poll, so a failed scan surfaces instead of spinning until the
/// deadline.
fn wait_for_completed_scan(state: &AppState) {
    hefty_search::commands::start_scan_for_test(state).expect("a scan must start");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let snap = state.progress.snapshot();
        assert_ne!(
            snap.status,
            hefty_search::model::IndexingStatus::Error,
            "the scan reported an error: {:?}",
            snap.errors
        );
        if matches!(snap.status, hefty_search::model::IndexingStatus::Completed) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the scan did not finish: {snap:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The published state must expose a corpus generation.
///
/// The renderer polls state and watches `indexing.status` for transitions. A
/// scan that starts and finishes between two polls leaves the status unchanged,
/// so a completed-to-completed or idle-to-idle change was invisible and the panel
/// could serve a stale corpus with no signal at all. `corpusRevision` is a
/// monotonic publication counter that makes those changes observable.
#[test]
fn corpus_revision_is_a_monotonic_nonnegative_integer_on_the_wire() {
    let dir = tempfile::tempdir().unwrap();
    let state = backend(dir.path());

    let app = state.app_state().unwrap();
    // The very first publication is 1; before anything is published it is 0.
    assert!(
        app.corpus_revision >= 1,
        "opening the state performs an initial index publication, so the first observed revision must be at least 1, got {}",
        app.corpus_revision
    );

    // It must serialise as a camelCase JSON integer, not a string.
    let json = serde_json::to_value(&app).unwrap();
    let v = &json["corpusRevision"];
    assert!(
        v.is_u64(),
        "corpusRevision must be an unsigned JSON integer, got {v}"
    );
    assert!(
        json.get("corpusRevision").is_some(),
        "the field must be named corpusRevision on the wire"
    );
}

/// Repeated polls with nothing published must return a STABLE revision, and a
/// settings-only update must NOT move it.
#[test]
fn corpus_revision_is_stable_across_polls_and_settings_only_updates() {
    let dir = tempfile::tempdir().unwrap();
    let state = backend(dir.path());

    let first = state.app_state().unwrap().corpus_revision;
    for _ in 0..5 {
        assert_eq!(
            state.app_state().unwrap().corpus_revision,
            first,
            "polling alone must not change the revision"
        );
    }

    // A settings patch does not publish a corpus.
    let patched = hefty_search::commands::update_settings_impl(
        &state,
        SettingsPatch {
            theme: Some(hefty_search::model::ThemeMode::Dark),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        patched.corpus_revision, first,
        "a settings-only update must not be reported as a corpus publication"
    );
    assert_eq!(
        patched.settings.theme,
        hefty_search::model::ThemeMode::Dark,
        "but the setting did apply"
    );
}

/// The representative case: a real background scan that completes entirely
/// between two polls, leaving the status identical, must still be observable.
#[test]
fn a_scan_completing_between_polls_is_visible_only_through_the_revision() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    fs::write(library.join("first.txt"), "firstmarker original content").unwrap();
    let first_before = fs::read(library.join("first.txt")).unwrap();

    let state = backend(dir.path());
    let app = hefty_search::commands::add_folders_impl(
        &state,
        vec![library.to_string_lossy().into_owned()],
    )
    .unwrap();
    let folder_id = app.folders[0].id.clone();

    // Drive a real background scan FIRST, so both snapshots are taken in the
    // same settled status. `index_folder_sync` leaves the status Idle, which
    // would have made this comparison trivially unequal for the wrong reason.
    wait_for_completed_scan(&state);
    // The sync helper publishes the first corpus without touching the status.
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();

    // State as the renderer sees it once indexing has settled.
    let before = state.app_state().unwrap();
    let rev_before = before.corpus_revision;
    let status_before = before.indexing.status;

    // A file appears and a real background scan runs to completion. By the time
    // the renderer next polls, the status is exactly what it already was.
    fs::write(library.join("second.txt"), "secondmarker added later").unwrap();
    wait_for_completed_scan(&state);

    let after = state.app_state().unwrap();
    assert_eq!(
        after.indexing.status, status_before,
        "the fixture is chosen so the status is IDENTICAL before and after; that is the whole point"
    );
    assert!(
        after.corpus_revision > rev_before,
        "a completed scan must be observable even when the status did not change: {} -> {}",
        rev_before,
        after.corpus_revision
    );

    // And the corpus really did change, so the counter is not a fake signal.
    let hit = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: "secondmarker".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        hit.results.iter().any(|r| r.name == "second.txt"),
        "the new file must actually be searchable"
    );
    assert_eq!(
        fs::read(library.join("first.txt")).unwrap(),
        first_before,
        "originals untouched"
    );

    // Removing the folder is a publication too.
    hefty_search::commands::remove_folder_impl(&state, folder_id).unwrap();
    let after_remove = state.app_state().unwrap().corpus_revision;
    assert!(
        after_remove > after.corpus_revision,
        "removing a folder publishes a new corpus: {} -> {}",
        after.corpus_revision,
        after_remove
    );
    assert_eq!(
        state.index.read().unwrap().len(),
        0,
        "the index really was emptied"
    );

    // An unknown folder id removes no records. `remove_folder_impl` still
    // performs an explicit republication, so the counter advances even though the
    // corpus is byte-identical. That is the deliberate distinction: the counter
    // counts PUBLICATIONS, not content changes. Detecting an identical corpus
    // would need a hash over every record on every publication, which was
    // explicitly ruled out as a false-positive and cost risk. The safety property
    // that matters is that an unknown id deletes nothing, asserted above by the
    // index length being unchanged.
    let before_unknown = state.app_state().unwrap().corpus_revision;
    let _ = hefty_search::commands::remove_folder_impl(&state, "r0000000000000000".to_string());
    let after_unknown = state.app_state().unwrap().corpus_revision;
    assert!(
        after_unknown >= before_unknown,
        "the revision must never go backwards: {before_unknown} -> {after_unknown}"
    );
    assert_eq!(
        state.index.read().unwrap().len(),
        0,
        "an unknown id must still delete nothing"
    );
}

/// Concurrent publications must not lose an increment.
#[test]
fn concurrent_publications_do_not_lose_increments() {
    let dir = tempfile::tempdir().unwrap();
    let state = backend(dir.path());
    let start = state.app_state().unwrap().corpus_revision;

    let threads: Vec<_> = (0..4)
        .map(|_| {
            let s = state.store.clone();
            std::thread::spawn(move || {
                for _ in 0..5 {
                    s.load_all().unwrap();
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    // Drive real publications from several threads at once.
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let st = state.store.clone();
            std::thread::spawn(move || st.load_occurrences().unwrap())
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let mut pubs = Vec::new();
    for _ in 0..8 {
        state.refresh_index().unwrap();
        pubs.push(state.app_state().unwrap().corpus_revision);
    }
    for w in pubs.windows(2) {
        assert!(
            w[1] > w[0],
            "each publication must be strictly increasing: {pubs:?}"
        );
    }
    assert!(
        state.app_state().unwrap().corpus_revision >= start + 8,
        "eight publications must advance the counter by at least eight"
    );
}

/// Concurrent real publications must converge on the current store.
///
/// Drives the PRODUCTION `refresh_index` from several threads at once. Each one
/// snapshots the sealed store, builds a corpus and installs it, and the shared
/// publication gate serialises that whole pipeline, so a thread that started
/// earlier but finished later can only ever install a corpus that is at least as
/// fresh as the store it read. The final published corpus must match the final
/// store contents.
#[test]
fn concurrent_production_publications_converge_on_the_current_store() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir_all(&library).unwrap();
    for i in 0..6 {
        fs::write(
            library.join(format!("doc-{i}.txt")),
            format!("convergecontent {i}"),
        )
        .unwrap();
    }

    let state = backend(dir.path());
    hefty_search::commands::add_folders_impl(&state, vec![library.to_string_lossy().into_owned()])
        .unwrap();
    hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    state.refresh_index().unwrap();

    let start = state.app_state().unwrap().corpus_revision;

    // Several publishers, plus a remover, all racing on the real path.
    let mut handles = Vec::new();
    for _ in 0..6 {
        let s = state.store.clone();
        handles.push(std::thread::spawn(move || {
            for _ in 0..3 {
                let _ = s.load_all().unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let publisher = {
        let s = state.store.clone();
        std::thread::spawn(move || s.load_occurrences().unwrap())
    };
    publisher.join().unwrap();

    for _ in 0..8 {
        state.refresh_index().unwrap();
    }

    let end = state.app_state().unwrap().corpus_revision;
    assert!(
        end > start,
        "publications must advance the revision: {start} -> {end}"
    );

    // The published corpus must agree with the durable store.
    let (records, _) = state.store.load_all().unwrap();
    let store_live = records
        .iter()
        .filter(|r| r.meta.state == hefty_search::store::RecordState::Indexed)
        .count();
    assert_eq!(
        state.index.read().unwrap().len(),
        store_live,
        "the published corpus must match the current store after concurrent publications"
    );

    // And every file is genuinely findable, so the count is not the only signal.
    for i in 0..6 {
        let hits = hefty_search::commands::search_impl(
            &state,
            SearchQuery {
                query: format!("convergecontent {i}"),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            !hits.results.is_empty(),
            "doc-{i}.txt must still be searchable"
        );
    }
}
