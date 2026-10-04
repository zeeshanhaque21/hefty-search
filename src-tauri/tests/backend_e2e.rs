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
    let id = record_id(&library);
    state.store.add_folder(&id, &library).unwrap();
    let files = hefty_search::indexer::collect_files(&library.canonicalize().unwrap()).unwrap();
    let present: std::collections::HashSet<String> = files.iter().map(|f| record_id(f)).collect();
    state.store.mark_missing(&present).unwrap();
    let (_, _) = state.store.load_all().unwrap();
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
