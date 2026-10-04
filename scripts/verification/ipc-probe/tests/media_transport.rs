//! Media-specific native IPC transport proof, through the real `get_preview`
//! production command macro.
//!
//! Scope, stated plainly. What is REAL here:
//!
//! - the production `#[tauri::command]` wrapper and `generate_handler!`
//!   dispatch, real argument-name resolution and real serde
//! - the real `Store` over a real SQLite file, sealed with `FixedKeyProvider`
//!   (never the OS keychain), real occurrence rows, real id resolution and real
//!   path-containment checks
//! - a REAL source file: the project fixture WAV, copied byte-for-byte into a
//!   project-local directory so canonicalization resolves an actual file, with
//!   the original compared before and after so the copy is proven non-destructive
//!
//! What is NOT real, and is never claimed:
//!
//! - no model load, no ASR, no decoder. The occurrence text and the stored
//!   duration are SYNTHETIC test data, set by hand and labelled as such. Nothing
//!   here proves semantic retrieval or transcription.
//! - occurrence vectors are saved EMPTY on purpose: this is a transport proof,
//!   not an embedding proof.
//! - no media bytes are served over the `hefty-media://` protocol. The URL is
//!   asserted as a STRING (scheme, `%23`-encoded id, no path leakage). Actually
//!   fetching bytes and seeking is the native protocol handler's job, proven
//!   there, not here.
//! - `MockRuntime` means no webview and no native window, so this is not a
//!   native UI E2E.

use frontend_ipc_probe as probe;
use hefty_search::model::MediaKind;
use hefty_search::state::AppState;
use hefty_search::store::{OccurrenceSecret, RecordMeta, RecordSecret, RecordState};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// SYNTHETIC transcript text. Not ASR output: this exists only to prove that an
/// encrypted occurrence payload survives the round trip through the wire.
const SYNTHETIC_TRANSCRIPT: &str = "synthetic transcript for transport test";

/// SYNTHETIC occurrence span, chosen as an obviously round test value rather
/// than anything derived from the fixture.
const SYNTHETIC_START: f64 = 3.0;
const SYNTHETIC_END: f64 = 7.0;

/// Duration of the real fixture WAV, from its own RIFF header: 280366 data
/// bytes at a 32000 byte/s rate. Computed from the file, so it is a real
/// property of the bytes, not a number typed in by hand. The fixture manifest
/// separately claims 14.0s, which does not match the file and is reported to the
/// coordinator rather than quietly copied.
const FIXTURE_WAV_DURATION_SECONDS: f64 = 8.761_437_5;

/// Scratch dir inside the project, never the global temp dir.
fn scratch() -> tempfile::TempDir {
    tempfile::tempdir_in(probe::scratch_root()).expect("project-local temp dir")
}

/// Repo root, so the read-only fixtures are found from the worktree.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("repo root")
}

/// Bytes of a read-only project fixture, read fresh.
///
/// Nothing here decodes the fixture. The bytes exist so canonicalization and the
/// store resolve a genuine file, and so the copy can be proven identical.
fn original_bytes(rel: &str) -> Vec<u8> {
    let path = repo_root().join(rel);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read fixture {}: {e}", path.display()))
}

/// Copies a fixture into a project-local directory and proves the copy is
/// byte-identical to the original.
///
/// Byte identity is a STRONGER claim than a matching digest: no hash function
/// and no digest crate is needed to say two files are the same file.
fn copy_fixture(rel: &str, into: &Path) -> (PathBuf, Vec<u8>) {
    let source = original_bytes(rel);
    let name = Path::new(rel)
        .file_name()
        .expect("fixture name")
        .to_string_lossy();
    let dest = into.join(name.as_ref());
    std::fs::create_dir_all(into).unwrap();
    std::fs::write(&dest, &source).expect("copy fixture into the project-local directory");

    let copied = std::fs::read(&dest).expect("read the copy");
    assert_eq!(
        copied.len(),
        source.len(),
        "the copy of {rel} must be the same length as the original"
    );
    assert!(
        copied == source,
        "the copy of {rel} must be byte-for-byte identical to the original"
    );

    let canonical = dest
        .canonicalize()
        .expect("canonicalize the copied fixture");
    assert!(canonical.is_file(), "{rel} must resolve to a real file");
    (canonical, source)
}

/// A real index containing one media record and one timed occurrence.
struct Seeded {
    app: tauri::App<tauri::test::MockRuntime>,
    /// Kept alive for the whole test: the index dir lives inside it.
    _dir: tempfile::TempDir,
    folder_id: String,
    record_id: String,
    occurrence_id: String,
    canonical: PathBuf,
    source_bytes: Vec<u8>,
    original_rel: &'static str,
}

/// Seeds a real store with one media record and one occurrence, then builds the
/// probe app over the SAME index dir.
///
/// The source file is a real fixture copy, so `resolve` finds a real file inside
/// a real selected root. The duration and span are synthetic labels; the vectors
/// are empty on purpose.
fn seed_media(
    original_rel: &'static str,
    kind: MediaKind,
    duration_seconds: f64,
    thumbnail: Option<Vec<u8>>,
) -> Seeded {
    let dir = scratch();
    let library = dir.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    let (canonical, source_bytes) = copy_fixture(original_rel, &library);

    let index_dir = dir.path().join("index");
    let models = dir.path().join("models");

    let folder_id =
        hefty_search::store::record_id(&dir.path().join("library").canonicalize().unwrap());
    let record_id = hefty_search::store::record_id(&canonical);
    let occurrence_id = hefty_search::store::Store::occurrence_id(&record_id, 0);

    {
        // Real AppState, real store, real fixed-key sealing. FixedKeyProvider
        // never touches the OS keychain.
        let state = AppState::open_for_test(index_dir.clone(), models.clone(), 42)
            .expect("open a real AppState over a project-local index");
        state
            .store
            .add_folder(&folder_id, &library.canonicalize().unwrap())
            .expect("select the fixture folder");

        state
            .store
            .upsert_record(
                &record_id,
                &RecordMeta {
                    kind,
                    state: RecordState::Indexed,
                    size_bytes: source_bytes.len() as i64,
                    modified_unix: 1_700_000_000,
                    folder_id: folder_id.clone(),
                },
                &RecordSecret {
                    path: canonical.to_string_lossy().into_owned(),
                    name: canonical
                        .file_name()
                        .expect("fixture name")
                        .to_string_lossy()
                        .into_owned(),
                    extension: canonical
                        .extension()
                        .expect("fixture extension")
                        .to_string_lossy()
                        .into_owned(),
                    // No record-level text: for media, the text lives on the
                    // occurrence, which is what this suite exercises.
                    text: String::new(),
                    width: None,
                    height: None,
                    timestamp_seconds: Some(duration_seconds),
                    ocr: false,
                    warning: None,
                },
                None,
                None,
            )
            .expect("upsert the real media record");

        state
            .store
            .save_occurrences(
                &record_id,
                &[(
                    SYNTHETIC_START,
                    SYNTHETIC_END,
                    OccurrenceSecret {
                        text: SYNTHETIC_TRANSCRIPT.to_string(),
                        // Vectors deliberately absent: transport only.
                        visual: None,
                        text_vector: None,
                        thumbnail,
                        transcript: true,
                    },
                )],
            )
            .expect("seal one real occurrence");
        state.refresh_index().expect("rebuild the in-memory index");
    }

    let app = probe::build_app(index_dir, models);
    Seeded {
        app,
        _dir: dir,
        folder_id,
        record_id,
        occurrence_id,
        canonical,
        source_bytes,
        original_rel,
    }
}

/// Asserts an error is a TYPED backend `HeftyError`, never a dispatch miss.
///
/// The harness's original false positive lived here: a command-lookup miss and
/// a handler error both arrive as `Err`, so "some error" proved nothing. These
/// assertions require a serialized backend error object with a real `kind`.
fn assert_typed_handler_error(err: &Value, context: &str) {
    let obj = err
        .as_object()
        .unwrap_or_else(|| panic!("{context}: expected a serialized HeftyError, got: {err}"));

    for field in ["kind", "message", "action"] {
        assert!(
            obj.get(field)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()),
            "{context}: a typed HeftyError must carry a non-empty `{field}`, got: {err}"
        );
    }

    let rendered = err.to_string();
    assert!(
        !rendered.contains("Command ") && !rendered.contains("not found"),
        "{context}: this must be a handler error, not a command-lookup miss: {rendered}"
    );
    assert!(
        !rendered.contains("invalid args") && !rendered.contains("missing"),
        "{context}: this must be a handler error, not an argument-binding miss: {rendered}"
    );
}

/// Minimal base64 decoder, so the sealed frame bytes can be compared to the
/// fixture EXACTLY rather than by digest.
///
/// The probe takes no dependency for this: a digest would need a crate, and a
/// digest is a weaker claim than byte equality anyway.
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for byte in input.bytes() {
        if byte == b'=' {
            break;
        }
        let value = ALPHABET.iter().position(|c| *c == byte)? as u32;
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// A wrong argument name must be refused by the ARGUMENT PARSER of a registered
/// command, naming the argument it wanted.
///
/// This is the regression that motivated the whole change. `get_preview` was not
/// registered in this harness, so every request answered "Command get_preview
/// not found"; the old assertions only asked for the absence of a parse failure,
/// so they passed without ever binding an argument. Before the fix this test
/// observed exactly that string.
#[test]
fn a_bad_argument_name_fails_at_the_parser_not_at_command_lookup() {
    let dir = scratch();
    let app = probe::build_app(dir.path().join("index"), dir.path().join("models"));

    let err = probe::invoke(&app, "get_preview", json!({ "id": "result-under-test" }))
        .expect_err("`id` is not a `get_preview` argument; the parser must refuse it");

    let rendered = err.to_string();
    println!("get_preview (bad arg name) rejected: {rendered}");
    assert!(
        rendered.contains("resultId"),
        "a registered command must name the argument it could not find, got: {rendered}"
    );
    assert!(
        !rendered.contains("not found"),
        "this must be an argument-binding failure, not a command-lookup miss: {rendered}"
    );
}

/// The representative deliverable: a real timed audio occurrence, previewed
/// through the real `get_preview` command macro.
///
/// Additive fields under test: `timestampSeconds` and the encoded `localUrl`.
/// Both must arrive intact, and the URL must leak neither the source path nor a
/// raw `#` fragment separator.
#[test]
fn timed_audio_occurrence_preview_carries_additive_fields_over_the_wire() {
    let seeded = seed_media(
        ".local/media-fixture/audio-001.wav",
        MediaKind::Audio,
        FIXTURE_WAV_DURATION_SECONDS,
        None,
    );

    let response = probe::invoke(
        &seeded.app,
        "get_preview",
        json!({ "resultId": seeded.occurrence_id.clone() }),
    )
    .expect("a real timed occurrence must resolve through the real handler");

    println!("get_preview (timed audio occurrence): {response}");

    // The opaque id round-trips byte-for-byte.
    assert_eq!(
        response["id"], seeded.occurrence_id,
        "the response must echo the exact id that was requested"
    );
    assert_eq!(
        response["kind"], "audio",
        "the record's real kind must survive the wire"
    );

    // Additive seek field, with the synthetic span clearly visible.
    assert_eq!(
        response["timestampSeconds"], SYNTHETIC_START,
        "the occurrence's own start must be carried, not the file duration"
    );

    // Duration must NOT masquerade as a creation date.
    assert!(
        response.get("createdAt").is_none(),
        "a media duration must never be formatted as a 1970 creation date: {response}"
    );

    // The playable URL: scheme, encoded separator, and nothing else.
    let url = response["localUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("audio preview must carry a localUrl: {response}"));
    println!("get_preview localUrl: {url}");
    let expected_tail = seeded.occurrence_id.replace('#', "%23");
    let expected_origin = if cfg!(windows) {
        "http://hefty-media.localhost"
    } else {
        "hefty-media://localhost"
    };
    assert_eq!(
        url,
        &format!("{expected_origin}/{expected_tail}"),
        "the URL must be the scheme plus the percent-encoded opaque id, and nothing else"
    );
    assert!(
        url.contains("%23"),
        "the occurrence separator must be encoded"
    );
    assert!(
        !url.contains('#'),
        "a raw `#` would start a URL fragment and be lost in transit: {url}"
    );
    let canonical = seeded.canonical.to_string_lossy();
    for leak in [canonical.as_ref(), "audio-001", ".wav", "/library"] {
        assert!(
            !url.contains(leak),
            "the URL must leak nothing about the source file, found `{leak}`: {url}"
        );
    }

    // The media record deliberately has no aggregate text. The production
    // wrapper must serialize this selected occurrence's cached transcript,
    // without pretending that the manually seeded text is real ASR output.
    assert_eq!(
        response["textKind"], "text",
        "a cached transcript must retain its preview kind across the wire: {response}"
    );
    assert_eq!(
        response["text"], SYNTHETIC_TRANSCRIPT,
        "the selected span, not aggregate or unrelated text, must cross the wire: {response}"
    );
    assert_eq!(response["truncated"], false);

    // Additive field absent rather than null for a text-only audio occurrence.
    assert!(
        response.get("thumbnailUrl").is_none(),
        "an audio occurrence has no frame, so the field must be omitted, not null: {response}"
    );

    // The fixture copy is byte-identical and the read-only original is untouched.
    assert_eq!(
        std::fs::read(&seeded.canonical).unwrap(),
        seeded.source_bytes,
        "the fixture copy must be unchanged by previewing"
    );
    assert_eq!(
        original_bytes(seeded.original_rel),
        seeded.source_bytes,
        "the READ-ONLY original fixture must be byte-identical after the run"
    );
}

/// A whole-file preview of the same record carries NO seek field.
///
/// This is the negative control for the additive-field claim: the same command
/// and the same record, addressed by bare id instead of occurrence id, must
/// produce a different response. Without it, "timestampSeconds is present" would
/// not show the field tracks the addressable occurrence.
#[test]
fn a_bare_record_id_omits_the_seek_field() {
    let seeded = seed_media(
        ".local/media-fixture/audio-001.wav",
        MediaKind::Audio,
        FIXTURE_WAV_DURATION_SECONDS,
        None,
    );

    let response = probe::invoke(
        &seeded.app,
        "get_preview",
        json!({ "resultId": seeded.record_id.clone() }),
    )
    .expect("the bare record id must resolve to the same real record");

    assert_eq!(response["id"], seeded.record_id);
    assert_eq!(response["kind"], "audio");
    assert!(
        response.get("timestampSeconds").is_none(),
        "a whole-file preview has no seek position, so the field must be omitted: {response}"
    );
    // The URL is still there: it addresses the file, not an occurrence.
    assert!(
        response["localUrl"]
            .as_str()
            .is_some_and(|u| u.starts_with("hefty-media://localhost/")),
        "a whole-file preview still gets a playable URL: {response}"
    );
    assert!(
        response.get("createdAt").is_none(),
        "audio reports no creation date: {response}"
    );
}

/// An occurrence ordinal the store does not own must produce a typed error and
/// NO media URL.
///
/// Without this, a forged `{recordId}#7` could look like a successful preview,
/// and the renderer would hold a URL for a moment the file does not contain.
#[test]
fn an_unowned_occurrence_ordinal_yields_no_media_url() {
    let seeded = seed_media(
        ".local/media-fixture/audio-001.wav",
        MediaKind::Audio,
        FIXTURE_WAV_DURATION_SECONDS,
        None,
    );

    let forged = format!("{}#7", seeded.record_id);
    let err = probe::invoke(&seeded.app, "get_preview", json!({ "resultId": forged }))
        .expect_err("an ordinal the store does not own must not resolve");

    println!("get_preview (unowned ordinal) error: {err}");
    assert_typed_handler_error(&err, "unowned occurrence ordinal");
    assert_eq!(err["kind"], "notFound", "{err}");
    assert!(
        err.get("localUrl").is_none(),
        "a failure must not carry a media URL: {err}"
    );
}

/// A malformed occurrence id is refused the same way, so `#` alone is not a
/// ticket to any record.
#[test]
fn a_malformed_occurrence_id_is_refused() {
    let seeded = seed_media(
        ".local/media-fixture/audio-001.wav",
        MediaKind::Audio,
        FIXTURE_WAV_DURATION_SECONDS,
        None,
    );

    for bad in ["#0", "abc#", "abc#-1", "abc#1#2"] {
        let err = probe::invoke(&seeded.app, "get_preview", json!({ "resultId": bad }))
            .expect_err(&format!("{bad} must be refused"));
        assert_typed_handler_error(&err, bad);
        assert_eq!(err["kind"], "notFound", "{bad} must not resolve: {err}");
    }
}

/// Removing the folder drops the record, so the same occurrence id stops
/// resolving. Removal goes through the real `remove_folder` command.
#[test]
fn removing_the_folder_stops_the_occurrence_from_resolving() {
    let mut seeded = seed_media(
        ".local/media-fixture/audio-001.wav",
        MediaKind::Audio,
        FIXTURE_WAV_DURATION_SECONDS,
        None,
    );

    probe::invoke(
        &seeded.app,
        "remove_folder",
        json!({ "folderId": seeded.folder_id.clone() }),
    )
    .expect("remove_folder must bind and run against the real store");

    let err = probe::invoke(
        &seeded.app,
        "get_preview",
        json!({ "resultId": seeded.occurrence_id.clone() }),
    )
    .expect_err("the record is gone, so its occurrence must not resolve");

    println!("get_preview (folder removed) error: {err}");
    assert_typed_handler_error(&err, "occurrence after folder removal");
    assert_eq!(err["kind"], "notFound", "{err}");
    assert!(
        err.get("localUrl").is_none(),
        "a removed record must not yield a media URL: {err}"
    );

    // The original media file is untouched by index removal.
    assert_eq!(
        std::fs::read(&seeded.canonical).unwrap(),
        seeded.source_bytes,
        "removing a folder must never delete the original media file"
    );
    seeded.folder_id.clear();
}

/// A deliberate control: an unregistered command name is NEVER an accepted media
/// envelope, whatever the payload looks like.
///
/// The frontend adapter sends snake_case names, so a harness that silently
/// accepted `getPreview` would be testing nothing. This asserts the lookup miss
/// is still a miss, so no test in this file can accidentally pass by hitting an
/// unregistered name.
#[test]
fn an_unregistered_command_is_never_an_accepted_media_envelope() {
    let seeded = seed_media(
        ".local/media-fixture/audio-001.wav",
        MediaKind::Audio,
        FIXTURE_WAV_DURATION_SECONDS,
        None,
    );

    let err = probe::invoke(
        &seeded.app,
        "getPreview",
        json!({ "resultId": seeded.occurrence_id.clone() }),
    )
    .expect_err("a camelCase adapter-style name is not a registered command");

    let rendered = err.to_string();
    println!("getPreview (unregistered) rejected: {rendered}");
    assert!(
        rendered.contains("not found"),
        "expected a command-lookup miss, got: {rendered}"
    );
    assert!(
        err.get("localUrl").is_none() && err.get("timestampSeconds").is_none(),
        "a lookup miss must never look like a media envelope: {err}"
    );
}

/// A video frame occurrence returns its SEALED JPEG bytes, byte for byte.
///
/// The bytes are a real project fixture JPEG, sealed into the occurrence exactly
/// as the extractor would, and compared after decoding the data URL. No decode
/// or resample of the source video happens: this proves the sealed bytes reach
/// the wire unchanged, not that a frame can be extracted.
#[test]
fn a_video_frame_occurrence_returns_the_sealed_jpeg_bytes() {
    let jpeg = original_bytes(".local/media-extraction/tmp/repro-frame-2s.jpg");
    assert!(
        jpeg.len() < hefty_search::extract::image::THUMB_MAX_BYTES,
        "the sealed-frame ceiling must be applied to a fixture that fits, got {} bytes",
        jpeg.len()
    );

    let seeded = seed_media(
        ".local/media-fixture/clip-001.mp4",
        MediaKind::Video,
        14.0,
        Some(jpeg.clone()),
    );

    let response = probe::invoke(
        &seeded.app,
        "get_preview",
        json!({ "resultId": seeded.occurrence_id.clone() }),
    )
    .expect("a real video frame occurrence must resolve through the real handler");

    assert_eq!(response["kind"], "video", "{response}");
    assert_eq!(response["timestampSeconds"], SYNTHETIC_START, "{response}");

    let data_url = response["thumbnailUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("a frame occurrence must carry a thumbnailUrl: {response}"));
    let payload = data_url
        .strip_prefix("data:image/jpeg;base64,")
        .unwrap_or_else(|| panic!("expected a JPEG base64 data URL, got: {data_url}"));

    let decoded = base64_decode(payload).expect("valid base64");
    assert_eq!(
        decoded.len(),
        jpeg.len(),
        "the delivered frame must be the sealed bytes, not a truncated body"
    );
    assert!(
        decoded == jpeg,
        "the delivered frame bytes must equal the sealed fixture bytes exactly"
    );
    // JPEG magic, so this is provably a JPEG body and not arbitrary bytes.
    assert_eq!(
        &decoded[..3],
        &[0xFF, 0xD8, 0xFF],
        "expected a JPEG SOI marker"
    );
}

/// An oversized sealed frame is omitted at the wire edge, not truncated.
///
/// The bytes are bounded when sealed AND re-bounded on the way to the renderer.
/// This drives the second bound: a sealed frame above the ceiling must produce
/// NO thumbnail URL rather than a clipped image the UI would render as truth.
#[test]
fn an_oversized_sealed_frame_is_omitted_rather_than_truncated() {
    let oversized = vec![0xA5u8; hefty_search::extract::image::THUMB_MAX_BYTES + 1];
    let seeded = seed_media(
        ".local/media-fixture/clip-001.mp4",
        MediaKind::Video,
        14.0,
        Some(oversized),
    );

    let response = probe::invoke(
        &seeded.app,
        "get_preview",
        json!({ "resultId": seeded.occurrence_id.clone() }),
    )
    .expect("the record itself still resolves; only the frame is bounded away");

    println!(
        "get_preview (oversized frame) thumbnailUrl present: {}",
        response.get("thumbnailUrl").is_some()
    );
    assert!(
        response.get("thumbnailUrl").is_none(),
        "an over-ceiling frame must be omitted, never partially served: {response}"
    );
    // The rest of the envelope is unaffected: this is a bounded field, not a
    // failed preview.
    assert_eq!(response["kind"], "video", "{response}");
    assert_eq!(response["timestampSeconds"], SYNTHETIC_START, "{response}");
}
