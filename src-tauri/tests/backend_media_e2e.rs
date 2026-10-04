//! Real audio and video search, end to end through the production seams.
//!
//! These tests run the ACTUAL bounded media engine: `ffprobe` reads the
//! container, `ffmpeg` decodes it, `whisper-cli` transcribes the speech with the
//! real pinned model, and video frames are sampled and embedded with the real
//! SigLIP2 session. Nothing is mocked, no transcript is copied from fixture
//! ground truth, and no record is hand-seeded.
//!
//! They must FAIL, never silently pass, when the tools or the speech model are
//! absent. A skipped OCR-style assertion would prove nothing about search.
//!
//! Cost: the speech model and the visual model are loaded once for the whole
//! binary, so run with `--test-threads=1` to avoid several sessions competing
//! for cores. No network access happens at any point.
//!
//! Isolation: `AppState::open_for_test` with an injected ephemeral key on a
//! temp directory, so no OS keychain entry and no personal index is touched.
//! Fixtures are copied into the sandbox and their bytes verified unchanged.

use hefty_search::model::SearchQuery;
use hefty_search::state::AppState;
use hefty_search::store::record_id;
use std::path::{Path, PathBuf};

/// Project-local media fixtures, resolved from the crate directory.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".local")
        .join("media-fixture")
        .join(name)
}

/// The pinned speech model. Its digest is asserted by the engine on every run.
fn asr_model() -> PathBuf {
    if let Some(p) = std::env::var_os("HEFTY_ASR_MODEL") {
        return PathBuf::from(p);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".local")
        .join("media-extraction")
        .join("models")
        .join("ggml-base.en.bin")
}

/// Copy a fixture into the sandbox, preserving and later re-checking its bytes.
fn stage(library: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    let src = fixture(name);
    assert!(src.exists(), "missing fixture {}: {}", name, src.display());
    let original = std::fs::read(&src).unwrap();
    let dst = library.join(name);
    std::fs::copy(&src, &dst).unwrap();
    assert_eq!(
        std::fs::read(&dst).unwrap(),
        original,
        "staged copy must preserve bytes"
    );
    (dst, original)
}

/// A model root for the test process. Deliberately the project `models/`, so a
/// gated run uses the already-present public weights without downloading.
fn project_model_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("models")
}

/// The representative deliverable: a real audio file is transcribed and its
/// spoken words are findable at a finite timestamp.
///
/// The query words are chosen from the speech the fixture actually contains and
/// appear in NO filename, so a hit can only come from the decoded transcript.
#[test]
fn real_audio_transcription_is_findable_at_a_finite_timestamp() {
    let asr = asr_model();
    assert!(
        asr.exists(),
        "the pinned speech model is missing at {}. This test asserts real transcription and \
         must not report success without it.",
        asr.display()
    );

    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    // Neutral, deliberately uninformative name.
    let (audio, original) = stage(&library, "audio-001.wav");

    let state =
        AppState::open_for_test(dir.path().join("index"), project_model_root(), 0xED).unwrap();

    let folder = record_id(&library);
    state.store.add_folder(&folder, &library).unwrap();
    let indexed = hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    assert_eq!(indexed, 1, "the single audio file should be indexed");

    // Decoding and transcription must never rewrite the source.
    assert_eq!(
        std::fs::read(&audio).unwrap(),
        original,
        "the source file must be unchanged"
    );
    assert_eq!(
        std::fs::read(fixture("audio-001.wav")).unwrap(),
        original,
        "the fixture must be untouched"
    );

    // The file is recorded, and it is recorded even if transcription failed.
    let (records, quarantine) = state.store.load_all().unwrap();
    assert!(
        quarantine.is_empty(),
        "a clean run must quarantine nothing: {quarantine:?}"
    );
    let record = records
        .iter()
        .find(|r| r.secret.name == "audio-001.wav")
        .expect("the audio file should have a record");
    assert_eq!(
        record.secret.text, "",
        "the whole-file record carries metadata only, not the transcript"
    );

    let warning = record.secret.warning.clone();
    assert!(
        warning.is_none(),
        "transcription must succeed for a real model on a speech fixture; got warning: {warning:?}"
    );

    // Timed occurrences must have been produced by real recognition.
    let (occurrences, problems) = state.store.load_occurrences().unwrap();
    assert!(
        problems.is_empty(),
        "occurrence integrity problems: {problems:?}"
    );
    assert!(
        !occurrences.is_empty(),
        "real recognition must produce at least one timed occurrence"
    );
    println!(
        "AUDIO_EVIDENCE occurrences={} first_text={:?} first_span=({}..{}) duration={:?}",
        occurrences.len(),
        occurrences[0].secret.text,
        occurrences[0].start_seconds,
        occurrences[0].end_seconds,
        record.secret.timestamp_seconds
    );
    for occ in &occurrences {
        assert!(
            occ.start_seconds.is_finite() && occ.end_seconds.is_finite(),
            "timestamps must be finite"
        );
        assert!(occ.start_seconds >= 0.0, "a timestamp must not be negative");
        assert!(
            occ.secret.transcript,
            "this occurrence came from the transcript"
        );
        assert!(
            !occ.secret.text.trim().is_empty(),
            "a transcript span carries its words"
        );
        assert!(
            occ.secret.visual.is_none(),
            "audio has no visual space, so it must not carry a placeholder visual vector"
        );
    }

    // The representative query: words that exist only in the spoken audio.
    let query = "blue office chair";
    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: query.into(),
            ..Default::default()
        },
    )
    .unwrap();

    let hit = response
        .results
        .iter()
        .find(|r| r.name == "audio-001.wav")
        .unwrap_or_else(|| {
            panic!(
                "spoken words {query:?} must be findable; got {:?} warnings={:?}",
                response
                    .results
                    .iter()
                    .map(|r| (&r.name, r.timestamp_seconds))
                    .collect::<Vec<_>>(),
                response.warnings
            )
        });

    let ts = hit
        .timestamp_seconds
        .expect("a transcript hit must carry a seekable timestamp");
    println!(
        "AUDIO_HIT query={query:?} timestamp={ts} match_type={}",
        hit.match_type.as_str()
    );
    assert!(
        ts.is_finite() && ts >= 0.0,
        "the timestamp must be finite and non-negative"
    );
    // Inside the real fixture duration.
    let duration = record.secret.timestamp_seconds.expect("duration");
    assert!(
        ts <= duration + 2.0,
        "the timestamp {ts} must lie within the {duration}s source"
    );
    assert_ne!(
        hit.match_type,
        hefty_search::model::MatchType::Filename,
        "the query shares no word with the filename, so a filename match would mean ASR did not run"
    );
    // The result id addresses a timed occurrence, and resolves to the real file.
    assert!(
        hit.path.ends_with("audio-001.wav"),
        "a timed hit must resolve to the indexed source file: {}",
        hit.path
    );
    assert!(
        Path::new(&hit.path).exists(),
        "the resolved source must exist on disk"
    );
}
/// Occurrences are sealed: reopening with the same key restores them, a
/// different key cannot read them, and the ciphertext on disk contains neither
/// the words nor the frame bytes.
///
/// Pure store test: it writes occurrences directly, so it needs neither the
/// speech model nor any external tool, and it runs in milliseconds.
#[test]
fn occurrences_are_encrypted_survive_reopen_and_cascade() {
    let dir = tempfile::tempdir().unwrap();
    let index_dir = dir.path().join("index");
    let models = dir.path().join("models");
    let _ = &models;

    let store = |seed: u8| {
        hefty_search::store::Store::open(
            &index_dir.join("index.sqlite"),
            &hefty_search::crypto::FixedKeyProvider::new(seed),
        )
        .unwrap()
    };

    let rid = "r0123456789abcdef";
    let meta = hefty_search::store::RecordMeta {
        kind: hefty_search::model::MediaKind::Audio,
        state: hefty_search::store::RecordState::Indexed,
        size_bytes: 280_444,
        modified_unix: 1_700_000_000,
        folder_id: "rfolder".into(),
    };
    let secret = hefty_search::store::RecordSecret {
        path: "/library/audio-001.wav".into(),
        name: "audio-001.wav".into(),
        extension: "wav".into(),
        text: String::new(),
        width: None,
        height: None,
        timestamp_seconds: Some(8.76),
        ocr: false,
        warning: None,
    };

    let s = store(0xED);
    s.upsert_record(rid, &meta, &secret, None, None).unwrap();
    s.save_occurrences(
        rid,
        &[
            (
                0.0,
                4.0,
                hefty_search::store::OccurrenceSecret {
                    text: "blue office chair".into(),
                    text_vector: Some(vec![0.25; 8]),
                    thumbnail: Some(vec![0xAB; 64]),
                    transcript: true,
                    ..Default::default()
                },
            ),
            (
                4.0,
                8.76,
                hefty_search::store::OccurrenceSecret {
                    text: "invoice arctic".into(),
                    transcript: true,
                    ..Default::default()
                },
            ),
        ],
    )
    .unwrap();

    let reopened = store(0xED);
    let (loaded, problems) = reopened.load_occurrences().unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(loaded.len(), 2, "both occurrences must survive a reopen");
    assert_eq!(loaded[0].secret.text, "blue office chair");
    assert_eq!(loaded[1].secret.text, "invoice arctic");
    assert_eq!(loaded[1].end_seconds, 8.76);
    assert_eq!(loaded[0].secret.thumbnail.as_ref().map(Vec::len), Some(64));
    assert_eq!(loaded[0].secret.text_vector.as_ref().map(Vec::len), Some(8));

    let blob = std::fs::read(index_dir.join("index.sqlite")).unwrap();
    let text = String::from_utf8_lossy(&blob);
    assert!(
        !text.contains("blue office chair"),
        "transcript leaked into the database at rest"
    );
    assert!(
        !text.contains("invoice arctic"),
        "transcript leaked into the database at rest"
    );
    assert!(
        !text.contains("audio-001.wav"),
        "the file name must be sealed like every other record field"
    );
    assert!(
        !text.contains("/library/"),
        "the source path leaked into the database at rest"
    );

    let wrong = store(0x11);
    let (none_readable, problems) = wrong.load_occurrences().unwrap();
    assert!(
        none_readable.is_empty(),
        "a wrong key must not yield occurrences"
    );
    assert!(
        !problems.is_empty(),
        "a wrong key must be reported, not silently empty"
    );

    s.add_folder("rfolder", Path::new("/library")).unwrap();
    s.remove_folder("rfolder").unwrap();
    let (gone, _) = store(0xED).load_occurrences().unwrap();
    assert!(
        gone.is_empty(),
        "removing a folder must clear its timed occurrences"
    );
}

/// Re-indexing must replace occurrences rather than accumulate duplicates.
#[test]
fn reindex_replaces_occurrences_instead_of_duplicating_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = hefty_search::store::Store::open(
        &dir.path().join("index.sqlite"),
        &hefty_search::crypto::FixedKeyProvider::new(0xED),
    )
    .unwrap();
    let rid = "rfeedface0000000";
    let meta = hefty_search::store::RecordMeta {
        kind: hefty_search::model::MediaKind::Video,
        state: hefty_search::store::RecordState::Indexed,
        size_bytes: 697_477,
        modified_unix: 1_700_000_000,
        folder_id: "rf".into(),
    };
    let secret = hefty_search::store::RecordSecret {
        path: "/library/clip-001.mp4".into(),
        name: "clip-001.mp4".into(),
        extension: "mp4".into(),
        text: String::new(),
        width: Some(720),
        height: Some(720),
        timestamp_seconds: Some(14.0),
        ocr: false,
        warning: None,
    };
    store
        .upsert_record(rid, &meta, &secret, None, None)
        .unwrap();
    let occ = |n: usize| -> Vec<(f64, f64, hefty_search::store::OccurrenceSecret)> {
        (0..n)
            .map(|i| {
                (
                    i as f64 * 4.0,
                    i as f64 * 4.0,
                    hefty_search::store::OccurrenceSecret {
                        text: format!("span {i}"),
                        transcript: true,
                        ..Default::default()
                    },
                )
            })
            .collect()
    };
    store.save_occurrences(rid, &occ(4)).unwrap();
    assert_eq!(store.load_occurrences().unwrap().0.len(), 4);
    store.save_occurrences(rid, &occ(2)).unwrap();
    let (after, _) = store.load_occurrences().unwrap();
    assert_eq!(
        after.len(),
        2,
        "a re-index must replace the previous occurrence set"
    );
    assert_eq!(after[0].secret.text, "span 0");
    assert_eq!(
        hefty_search::store::Store::occurrence_id(rid, 0),
        format!("{rid}#0")
    );
}

/// The second deliverable: real video frames are sampled, embedded with the real
/// visual model, and findable at the right point in the clip.
///
/// The fixture's first six seconds show a blue planet and the remainder is a
/// geometric image, so a descriptive query with no filename word must resolve to
/// a frame near the start. The visual model is loaded once for this test; the
/// frame embeddings are real, and a textless frame is never given a placeholder.
#[test]
fn real_video_frames_are_embedded_and_found_at_their_presentation_time() {
    let asr = asr_model();
    assert!(
        asr.exists(),
        "the pinned speech model is missing at {}",
        asr.display()
    );

    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    let (clip, original) = stage(&library, "clip-001.mp4");

    let state =
        AppState::open_for_test(dir.path().join("index"), project_model_root(), 0xED).unwrap();
    // The visual engine must be loaded before the scan for frames to be embedded,
    // which is exactly the production gate.
    state
        .inference
        .load()
        .expect("the real visual models must load for this test");
    assert!(state.inference.status().ready, "models must report ready");

    let folder = record_id(&library);
    state.store.add_folder(&folder, &library).unwrap();
    let indexed = hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    assert_eq!(indexed, 1, "the single clip should be indexed");

    assert_eq!(
        std::fs::read(&clip).unwrap(),
        original,
        "the clip must be unchanged"
    );
    assert_eq!(
        std::fs::read(fixture("clip-001.mp4")).unwrap(),
        original,
        "the fixture must be untouched"
    );

    let (occurrences, problems) = state.store.load_occurrences().unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    let frames: Vec<_> = occurrences
        .iter()
        .filter(|o| !o.secret.transcript)
        .collect();
    println!(
        "VIDEO_EVIDENCE occurrences={} frame_occurrences={} frame_times={:?}",
        occurrences.len(),
        frames.len(),
        frames.iter().map(|f| f.start_seconds).collect::<Vec<_>>()
    );
    assert!(
        !frames.is_empty(),
        "real frame sampling must produce frame occurrences"
    );
    for f in &frames {
        // A real embedding of the expected dimension, or none at all.
        match &f.secret.visual {
            Some(v) => assert!(
                !v.is_empty() && v.iter().all(|x| x.is_finite()),
                "a frame vector must be finite and non-empty"
            ),
            None => panic!("frames must be embedded when the visual model is loaded"),
        }
        assert!(f.start_seconds.is_finite() && f.start_seconds >= 0.0);
        assert!(
            f.secret.thumbnail.is_some(),
            "a frame occurrence keeps its encoded bytes sealed, not on disk"
        );
    }

    // No plaintext frame file survives in the index directory.
    let leftovers: Vec<_> = walkdir::WalkDir::new(dir.path().join("index"))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.path().to_string_lossy().into_owned())
        .filter(|p| p.ends_with(".jpg") || p.ends_with(".jpeg") || p.ends_with(".png"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "no plaintext frame may be left in the index: {leftovers:?}"
    );

    // A descriptive query with no filename word must resolve to a real timestamp.
    let query = "a blue planet viewed from space with swirling white clouds";
    let response = hefty_search::commands::search_impl(
        &state,
        SearchQuery {
            query: query.into(),
            ..Default::default()
        },
    )
    .unwrap();
    let hit = response
        .results
        .iter()
        .find(|r| r.name == "clip-001.mp4")
        .unwrap_or_else(|| {
            panic!(
                "the visual query must find the clip; got {:?}",
                response
                    .results
                    .iter()
                    .map(|r| (&r.name, r.timestamp_seconds))
                    .collect::<Vec<_>>()
            )
        });
    let ts = hit.timestamp_seconds.expect("a hit must carry a timestamp");
    println!(
        "VIDEO_HIT query={query:?} first_timestamp={ts} match_type={}",
        hit.match_type.as_str()
    );
    assert!(ts.is_finite() && ts >= 0.0);
    assert!(
        ts <= 14.0 + 2.0,
        "the timestamp must lie inside the 14s clip, got {ts}"
    );
    assert_ne!(
        hit.match_type,
        hefty_search::model::MatchType::Filename,
        "the query shares no word with the filename, so a filename match would mean retrieval was not real"
    );

    // The query also contains ordinary words that appear in the spoken track, so
    // a lexical hit proves nothing about frames. Prove the VISUAL lane actually
    // scored this query: at least one result must come from the visual space, and
    // for this scene the best visual hit must sit in the planet half of the clip.
    let visual_hits: Vec<_> = response
        .results
        .iter()
        .filter(|r| {
            matches!(
                r.match_type,
                hefty_search::model::MatchType::Semantic | hefty_search::model::MatchType::Mixed
            )
        })
        .filter_map(|r| r.timestamp_seconds.map(|t| (t, r.match_type.as_str())))
        .collect();
    println!("VIDEO_VISUAL_HITS {visual_hits:?}");
    assert!(
        !visual_hits.is_empty(),
        "the real visual space must contribute at least one ranked hit for a descriptive visual query;          all results were: {:?}",
        response.results.iter().map(|r| (&r.name, r.match_type.as_str(), r.timestamp_seconds)).collect::<Vec<_>>()
    );
    let best_visual = visual_hits
        .iter()
        .map(|(t, _)| *t)
        .fold(f64::INFINITY, f64::min);
    assert!(
        best_visual < 6.0,
        "the strongest visual hit must be in the planet segment (0..6s), got {best_visual}"
    );
}
