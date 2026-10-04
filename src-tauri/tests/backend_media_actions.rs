//! Result actions and previews must work for a TIMED media occurrence.
//!
//! A media search result carries the id `{recordId}#{ordinal}`, not the bare
//! record id. Every command that acts on a result id used to look the id up with
//! an exact record-id match, so preview, open, reveal, copy-path and rename all
//! returned "no longer in the index" for any media hit. These tests drive the
//! real command implementations against a real indexed source; no OS action is
//! performed and no GUI is launched.
//!
//! Pure store plus a real selected source file, which is allowed here because
//! this is an ACTION seam, not a semantic-retrieval proof. Semantic retrieval is
//! proven separately in tests/backend_media_e2e.rs.

use hefty_search::model::SearchQuery;
use hefty_search::state::AppState;
use hefty_search::store::{OccurrenceSecret, RecordMeta, RecordSecret, RecordState};
use std::path::{Path, PathBuf};

/// A real selected source file with real bytes, so preview and action seams have
/// a genuine file to resolve to.
fn write_source(library: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    std::fs::create_dir_all(library).unwrap();
    let path = library.join(name);
    // Small but genuinely playable-shaped bytes; the tests never decode or play it.
    let body = "hefty-media-fixture-bytes-".repeat(64);
    std::fs::write(&path, &body).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    (path, bytes)
}

fn audio_record_meta() -> RecordMeta {
    RecordMeta {
        kind: hefty_search::model::MediaKind::Audio,
        state: RecordState::Indexed,
        size_bytes: 4096,
        modified_unix: 1_700_000_000,
        folder_id: "rfolder".into(),
    }
}

fn audio_secret(path: &str, duration: f64) -> RecordSecret {
    RecordSecret {
        path: path.to_string(),
        name: "clip.wav".into(),
        extension: "wav".into(),
        text: String::new(),
        width: None,
        height: None,
        timestamp_seconds: Some(duration),
        ocr: false,
        warning: None,
    }
}

/// The bug: a timed occurrence id resolves to nothing in `load_record`.
#[test]
fn preview_for_a_timed_occurrence_id_resolves_to_its_source() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (source, bytes) = write_source(&library, "clip.wav");
    let canonical = source.canonicalize().unwrap();

    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 0xED).unwrap();
    let rid = hefty_search::store::record_id(&canonical);
    state.store.add_folder("rfolder", &library).unwrap();
    state
        .store
        .upsert_record(
            &rid,
            &audio_record_meta(),
            &audio_secret(canonical.to_str().unwrap(), 8.76),
            None,
            None,
        )
        .unwrap();
    state
        .store
        .save_occurrences(
            &rid,
            &[(
                2.0,
                6.0,
                OccurrenceSecret {
                    text: "blue office chair".into(),
                    transcript: true,
                    ..Default::default()
                },
            )],
        )
        .unwrap();
    state.refresh_index().unwrap();

    let occ_id = hefty_search::store::Store::occurrence_id(&rid, 0);
    let preview = hefty_search::commands::get_preview_impl(&state, occ_id.clone())
        .expect("a timed occurrence id must resolve to its indexed source");

    assert_eq!(
        preview.name, "clip.wav",
        "the preview must describe the real source file"
    );
    assert_eq!(preview.path, canonical.to_string_lossy());
    assert_eq!(preview.kind, hefty_search::model::MediaKind::Audio);
    assert_eq!(
        preview.timestamp_seconds,
        Some(2.0),
        "the preview must carry the occurrence's own timestamp"
    );
    let url = preview
        .local_url
        .expect("an audio preview must expose a playable source URL");
    // The canonical form is `hefty-media://localhost/{encoded-id}`. The older
    // `hefty-media://media/{raw-id}` form put a raw `#` in the URL, and a fragment
    // is never transmitted, so the handler could not tell which occurrence was
    // asked for. These assertions follow the canonical form and still pin the
    // properties that matter: no path, no file name, and the exact same id back.
    let expected_prefix = if cfg!(windows) {
        "http://hefty-media.localhost/"
    } else {
        "hefty-media://localhost/"
    };
    assert!(
        url.starts_with(expected_prefix),
        "expected {expected_prefix}, got {url}"
    );
    assert!(
        !url.contains('#'),
        "the occurrence separator must stay encoded: {url}"
    );
    assert!(
        !url.contains("/library") && !url.contains("clip.wav"),
        "the URL must not embed a filesystem path or file name: {url}"
    );
    assert_eq!(
        hefty_search::media::decode_media_id_from_url(&url).as_deref(),
        Some(occ_id.as_str()),
        "the URL must address the same opaque id: {url}"
    );

    // A plain record id must keep working exactly as before.
    let plain = hefty_search::commands::get_preview_impl(&state, rid.clone())
        .expect("a plain record id must still resolve");
    assert_eq!(plain.name, "clip.wav");
    assert_eq!(
        plain.timestamp_seconds, None,
        "a whole-file preview has no occurrence timestamp"
    );

    assert_eq!(
        std::fs::read(&source).unwrap(),
        bytes,
        "no action may modify the source"
    );
}

/// The created-date bug: media DURATION was formatted as a creation date, which
/// renders a 1970 timestamp for an 8.76 second clip.
#[test]
fn preview_never_reports_a_media_duration_as_a_creation_date() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (source, _) = write_source(&library, "clip.wav");
    let canonical = source.canonicalize().unwrap();
    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 0xED).unwrap();
    state.store.add_folder("rfolder", &library).unwrap();
    let rid = hefty_search::store::record_id(&canonical);
    state
        .store
        .upsert_record(
            &rid,
            &audio_record_meta(),
            &audio_secret(canonical.to_str().unwrap(), 8.76),
            None,
            None,
        )
        .unwrap();
    state.refresh_index().unwrap();

    let preview = hefty_search::commands::get_preview_impl(&state, rid.clone()).unwrap();
    assert_eq!(
        preview.created_at, None,
        "there is no valid creation-date basis for a media file, so none may be invented"
    );
    // The modification date is real file metadata and must survive.
    assert!(
        preview.modified_at.is_some(),
        "the real modification date is still reported"
    );

    // A text document still reports its creation basis, proving the change is scoped.
    let txt = library.join("notes.md");
    std::fs::write(&txt, "hello").unwrap();
    let tcanon = txt.canonicalize().unwrap();
    let dmeta = RecordMeta {
        kind: hefty_search::model::MediaKind::Document,
        state: RecordState::Indexed,
        size_bytes: 5,
        modified_unix: 1_700_000_000,
        folder_id: "rfolder".into(),
    };
    let dsecret = RecordSecret {
        path: tcanon.to_str().unwrap().into(),
        name: "notes.md".into(),
        extension: "md".into(),
        text: "hello".into(),
        width: None,
        height: None,
        timestamp_seconds: Some(1_700_000_000.0),
        ocr: false,
        warning: None,
    };
    let did = hefty_search::store::record_id(&tcanon);
    state
        .store
        .upsert_record(&did, &dmeta, &dsecret, None, None)
        .unwrap();
    state.refresh_index().unwrap();
    let dprev = hefty_search::commands::get_preview_impl(&state, did).unwrap();
    assert!(
        dprev.created_at.is_some(),
        "a document keeps its real creation basis"
    );
}

/// Malformed, out-of-range and hostile ids must be refused, never resolved to an
/// arbitrary path.
#[test]
fn hostile_and_invalid_occurrence_ids_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (source, _) = write_source(&library, "clip.wav");
    let canonical = source.canonicalize().unwrap();
    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 0xED).unwrap();
    state.store.add_folder("rfolder", &library).unwrap();
    let rid = hefty_search::store::record_id(&canonical);
    state
        .store
        .upsert_record(
            &rid,
            &audio_record_meta(),
            &audio_secret(canonical.to_str().unwrap(), 8.76),
            None,
            None,
        )
        .unwrap();
    state
        .store
        .save_occurrences(
            &rid,
            &[(
                0.0,
                4.0,
                OccurrenceSecret {
                    text: "x".into(),
                    transcript: true,
                    ..Default::default()
                },
            )],
        )
        .unwrap();
    state.refresh_index().unwrap();

    for bad in [
        format!("{rid}#../.."),
        format!("{rid}#-1"),
        format!("{rid}#99999"),
        format!("{rid}#"),
        format!("{rid}##0"),
        format!("{rid}#abc"),
        "#0".to_string(),
        format!("{rid}#0/0"),
    ] {
        let err = hefty_search::commands::get_preview_impl(&state, bad.clone());
        assert!(
            err.is_err(),
            "hostile id {bad:?} must be refused rather than resolved to a path"
        );
    }

    // A well-formed occurrence id for a record that does not exist is refused too.
    let ghost = hefty_search::store::Store::occurrence_id("r0000000000000000", 0);
    assert!(hefty_search::commands::get_preview_impl(&state, ghost).is_err());
}

/// Removing the folder must revoke preview: the source is no longer inside any
/// selected root.
#[test]
fn preview_is_refused_after_the_folder_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (source, _) = write_source(&library, "clip.wav");
    let canonical = source.canonicalize().unwrap();
    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 0xED).unwrap();
    state.store.add_folder("rfolder", &library).unwrap();
    let rid = hefty_search::store::record_id(&canonical);
    state
        .store
        .upsert_record(
            &rid,
            &audio_record_meta(),
            &audio_secret(canonical.to_str().unwrap(), 8.76),
            None,
            None,
        )
        .unwrap();
    state
        .store
        .save_occurrences(
            &rid,
            &[(
                0.0,
                4.0,
                OccurrenceSecret {
                    text: "x".into(),
                    transcript: true,
                    ..Default::default()
                },
            )],
        )
        .unwrap();
    state.refresh_index().unwrap();

    let occ = hefty_search::store::Store::occurrence_id(&rid, 0);
    assert!(hefty_search::commands::get_preview_impl(&state, occ.clone()).is_ok());

    hefty_search::commands::remove_folder_impl(&state, "rfolder".to_string()).unwrap();
    state.refresh_index().unwrap();
    assert!(
        hefty_search::commands::get_preview_impl(&state, occ).is_err(),
        "removing the folder must revoke preview for its media"
    );
}

/// A search result for a media file must be actionable end to end.
#[test]
fn media_search_result_is_actionable_through_the_real_command() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (source, bytes) = write_source(&library, "clip.wav");
    let canonical = source.canonicalize().unwrap();
    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 0xED).unwrap();
    state.store.add_folder("rfolder", &library).unwrap();
    let rid = hefty_search::store::record_id(&canonical);
    state
        .store
        .upsert_record(
            &rid,
            &audio_record_meta(),
            &audio_secret(canonical.to_str().unwrap(), 8.76),
            None,
            None,
        )
        .unwrap();
    state
        .store
        .save_occurrences(
            &rid,
            &[(
                3.0,
                7.0,
                OccurrenceSecret {
                    text: "blue office chair".into(),
                    transcript: true,
                    ..Default::default()
                },
            )],
        )
        .unwrap();
    state.refresh_index().unwrap();

    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: "blue office chair".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let hit = response
        .results
        .iter()
        .find(|r| r.name == "clip.wav")
        .expect("the spoken span must match");
    assert_eq!(hit.timestamp_seconds, Some(3.0));
    assert!(
        hit.id.contains('#'),
        "a media hit must carry an occurrence id"
    );

    // The action seam must accept exactly the id the search handed out.
    let preview = hefty_search::commands::get_preview_impl(&state, hit.id.clone()).unwrap();
    assert_eq!(preview.timestamp_seconds, Some(3.0));
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
}
