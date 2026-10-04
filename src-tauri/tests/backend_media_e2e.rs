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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".local").join("media-fixture").join(name)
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
    assert_eq!(std::fs::read(&dst).unwrap(), original, "staged copy must preserve bytes");
    (dst, original)
}

/// A model root for the test process. Deliberately the project `models/`, so a
/// gated run uses the already-present public weights without downloading.
fn project_model_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("models")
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

    let state = AppState::open_for_test(
        dir.path().join("index"),
        project_model_root(),
        0xED,
    )
    .unwrap();

    let folder = record_id(&library);
    state.store.add_folder(&folder, &library).unwrap();
    let indexed = hefty_search::commands::index_folder_sync(&state, &library).unwrap();
    assert_eq!(indexed, 1, "the single audio file should be indexed");

    // Decoding and transcription must never rewrite the source.
    assert_eq!(std::fs::read(&audio).unwrap(), original, "the source file must be unchanged");
    assert_eq!(std::fs::read(fixture("audio-001.wav")).unwrap(), original, "the fixture must be untouched");

    // The file is recorded, and it is recorded even if transcription failed.
    let (records, quarantine) = state.store.load_all().unwrap();
    assert!(quarantine.is_empty(), "a clean run must quarantine nothing: {quarantine:?}");
    let record = records
        .iter()
        .find(|r| r.secret.name == "audio-001.wav")
        .expect("the audio file should have a record");
    assert_eq!(record.secret.text, "", "the whole-file record carries metadata only, not the transcript");

    let warning = record.secret.warning.clone();
    assert!(
        warning.is_none(),
        "transcription must succeed for a real model on a speech fixture; got warning: {warning:?}"
    );

    // Timed occurrences must have been produced by real recognition.
    let (occurrences, problems) = state.store.load_occurrences().unwrap();
    assert!(problems.is_empty(), "occurrence integrity problems: {problems:?}");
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
        assert!(occ.secret.transcript, "this occurrence came from the transcript");
        assert!(!occ.secret.text.trim().is_empty(), "a transcript span carries its words");
        assert!(
            occ.secret.visual.is_none(),
            "audio has no visual space, so it must not carry a placeholder visual vector"
        );
    }

    // The representative query: words that exist only in the spoken audio.
    let query = "blue office chair";
    let response =
        hefty_search::commands::search_impl(&state, SearchQuery { query: query.into(), ..Default::default() }).unwrap();

    let hit = response
        .results
        .iter()
        .find(|r| r.name == "audio-001.wav")
        .unwrap_or_else(|| {
            panic!(
                "spoken words {query:?} must be findable; got {:?} warnings={:?}",
                response.results.iter().map(|r| (&r.name, r.timestamp_seconds)).collect::<Vec<_>>(),
                response.warnings
            )
        });

    let ts = hit.timestamp_seconds.expect("a transcript hit must carry a seekable timestamp");
    println!("AUDIO_HIT query={query:?} timestamp={ts} match_type={}", hit.match_type.as_str());
    assert!(ts.is_finite() && ts >= 0.0, "the timestamp must be finite and non-negative");
    // Inside the real fixture duration.
    let duration = record.secret.timestamp_seconds.expect("duration");
    assert!(ts <= duration + 2.0, "the timestamp {ts} must lie within the {duration}s source");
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
    assert!(Path::new(&hit.path).exists(), "the resolved source must exist on disk");
}