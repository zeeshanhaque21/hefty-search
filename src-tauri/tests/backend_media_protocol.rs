//! The media protocol must actually serve bytes, not just hand back a URL.
//!
//! A timed result id is `{recordId}#{ordinal}`, and `#` starts a URL fragment.
//! A URL built by interpolating that id raw loses the occurrence entirely: the
//! fragment is never sent to the server, so the handler would see the bare
//! record id and could not tell which occurrence was requested. These tests pin
//! the encoding, the resolution, and the byte-range behaviour.

use hefty_search::state::AppState;
use hefty_search::store::{OccurrenceSecret, RecordMeta, RecordSecret, RecordState};
use std::path::{Path, PathBuf};

/// The real, codec-validated WAV from `.local/media-fixture`, copied into the
/// test's own scratch library and never modified at the source.
///
/// The previous fixture wrote 4096 pseudo-random bytes into a `.wav` name. That
/// is fine for a byte-range unit test but it is not a playable file, so it could
/// never demonstrate that this protocol serves real media. This copies the
/// actual fixture and asserts byte equality against the untouched original, so
/// the source is provably intact and the served bytes are provably the source.
const FIXTURE: &str = "audio-001.wav";
const FIXTURE_SIZE: usize = 280_444;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
}

/// Copy the real WAV into `library` and return `(file path, original bytes)`.
fn write_wav(library: &Path) -> (PathBuf, Vec<u8>) {
    std::fs::create_dir_all(library).unwrap();
    let original = std::fs::read(repo_root().join(".local/media-fixture").join(FIXTURE))
        .expect("the media fixture must exist");
    assert_eq!(
        original.len(),
        FIXTURE_SIZE,
        "fixture size drifted from the manifest"
    );
    assert_eq!(&original[0..4], b"RIFF");
    assert_eq!(&original[8..12], b"WAVE");
    let path = library.join(FIXTURE);
    std::fs::write(&path, &original).unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        original,
        "the copy must be byte-identical"
    );
    (path, original)
}

fn audio_meta(size: i64) -> RecordMeta {
    RecordMeta {
        kind: hefty_search::model::MediaKind::Audio,
        state: RecordState::Indexed,
        size_bytes: size,
        modified_unix: 1_700_000_000,
        folder_id: "rfolder".into(),
    }
}

fn audio_secret(path: &str, duration: f64, _size: i64) -> RecordSecret {
    RecordSecret {
        path: path.to_string(),
        name: FIXTURE.into(),
        extension: "wav".into(),
        text: String::new(),
        width: None,
        height: None,
        timestamp_seconds: Some(duration),
        ocr: false,
        warning: None,
    }
}

/// Seed one indexed record for a REAL FILE inside the selected `library`.
///
/// The stored path is the file's canonical path, which is what the indexer
/// actually writes. Storing the library DIRECTORY instead is the bug this file
/// previously had: the protocol correctly refused it as "not a regular file", so
/// every valid id 404'd while the range parser and the URL encoder passed.
fn seeded(dir: &Path, library: &Path, size: i64) -> (AppState, String) {
    let state = AppState::open_for_test(dir.join("index"), dir.join("models"), 0xED).unwrap();
    state.store.add_folder("rfolder", &library).unwrap();
    let file = library.join(FIXTURE).canonicalize().unwrap();
    let rid = hefty_search::store::record_id(&file);
    state
        .store
        .upsert_record(
            &rid,
            &audio_meta(size),
            &audio_secret(file.to_str().unwrap(), 8.76, size),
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
    (state, rid)
}

/// The confirmed bug: the id's `#` became a fragment, so the id a handler would
/// receive is not the id the search handed out.
#[test]
fn media_url_percent_encodes_the_timed_id_so_no_fragment_is_lost() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (_, original) = write_wav(&library);
    let (state, rid) = seeded(dir.path(), &library, original.len() as i64);

    let occ_id = hefty_search::store::Store::occurrence_id(&rid, 0);
    assert!(
        occ_id.contains('#'),
        "the fixture id must contain the separator"
    );

    let url = hefty_search::media::media_url(&occ_id);
    assert!(
        !url.contains('#'),
        "the raw '#' must not survive into the URL as a fragment delimiter: {url}"
    );
    assert!(
        url.contains("%23"),
        "the separator must be percent-encoded: {url}"
    );
    assert!(
        !url.contains("/library") && !url.contains("clip.wav"),
        "no filesystem path or name may appear: {url}"
    );

    // Decoding the URL's id must give back the exact same opaque id, and it must
    // still resolve through the shared action resolver.
    let decoded = hefty_search::media::decode_media_id_from_url(&url).expect("the URL must decode");
    assert_eq!(decoded, occ_id, "the round trip must be exact");
    let preview = hefty_search::commands::get_preview_impl(&state, decoded.clone()).unwrap();
    assert_eq!(
        preview.timestamp_seconds,
        Some(3.0),
        "the right occurrence must resolve"
    );

    // The URL the preview actually hands the renderer must satisfy both.
    let preview_url = preview.local_url.unwrap();
    assert!(!preview_url.contains('#'));
    assert_eq!(
        hefty_search::media::decode_media_id_from_url(&preview_url).unwrap(),
        occ_id
    );
}

/// The protocol handler must return the real bytes of the indexed source.
#[test]
fn protocol_serves_the_real_source_bytes_for_an_indexed_id() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (_, original) = write_wav(&library);
    let (state, rid) = seeded(dir.path(), &library, original.len() as i64);

    let occ_id = hefty_search::store::Store::occurrence_id(&rid, 0);
    let url = hefty_search::media::media_url(&occ_id);

    // Full GET: 200 with the entire file, byte-for-byte.
    let resp = hefty_search::media::serve_media(&state.store, &req("GET", &url, None));
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(
        resp.body(),
        &original[..],
        "the body must be the real source bytes"
    );
    assert_eq!(
        header(&resp, "accept-ranges").as_deref(),
        Some("bytes"),
        "the resource must advertise range support"
    );

    // HEAD: metadata only, truthful length, and no body.
    let head = hefty_search::media::serve_media(&state.store, &req("HEAD", &url, None));
    assert_eq!(head.status().as_u16(), 200);
    assert!(head.body().is_empty(), "HEAD must not return a body");
    assert_eq!(
        header(&head, "content-length").as_deref(),
        Some(original.len().to_string().as_str())
    );

    // A bounded range: 206 with a correct Content-Range and exactly those bytes.
    let range =
        hefty_search::media::serve_media(&state.store, &req("GET", &url, Some("bytes=0-63")));
    assert_eq!(range.status().as_u16(), 206);
    assert_eq!(
        range.body(),
        &original[0..64],
        "the range body must equal the original slice"
    );
    assert_eq!(
        header(&range, "content-range").as_deref(),
        Some(format!("bytes 0-63/{}", original.len()).as_str())
    );
    assert_eq!(header(&range, "content-length").as_deref(), Some("64"));
}

/// Range parsing must be checked arithmetic, with no underflow on an empty file
/// and no wraparound on a huge suffix.
#[test]
fn range_parsing_is_checked_and_refuses_unsatisfiable_requests() {
    // A suffix range on a known length.
    let r = hefty_search::media::parse_range_header("bytes=-64", 4096)
        .expect("a suffix range is valid");
    assert_eq!(r, (4032, 4096));

    // An open-ended range.
    let r = hefty_search::media::parse_range_header("bytes=4000-", 4096).unwrap();
    assert_eq!(r, (4000, 4096));

    // Unsatisfiable: start beyond the end.
    let err = hefty_search::media::parse_range_header("bytes=99999-", 4096).unwrap_err();
    assert_eq!(err.status, 416);
    assert_eq!(
        header_of_err(&err, "content-range").as_deref(),
        Some("bytes */4096")
    );

    // Malformed and multi-range are refused, not guessed at.
    for bad in [
        "bytes=abc",
        "bytes=",
        "bytes=10-5",
        "bytes=0-1,3-4",
        "items=0-1",
        "bytes=--5",
    ] {
        let e = hefty_search::media::parse_range_header(bad, 4096).unwrap_err();
        assert!(
            e.status == 400 || e.status == 416,
            "{bad:?} must be refused with 400 or 416, got {}",
            e.status
        );
    }

    // An empty file must not underflow.
    let e = hefty_search::media::parse_range_header("bytes=0-0", 0).unwrap_err();
    assert_eq!(e.status, 416);
    assert_eq!(
        header_of_err(&e, "content-range").as_deref(),
        Some("bytes */0")
    );
}

/// A file larger than the body cap must not be served whole, and must not be
/// silently truncated either.
#[test]
fn oversized_source_is_refused_rather_than_truncated() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (_, original) = write_wav(&library);
    let (state, rid) = seeded(dir.path(), &library, original.len() as i64);
    let url = hefty_search::media::media_url(&hefty_search::store::Store::occurrence_id(&rid, 0));

    // A sparse file larger than the cap. Created with set_len so no real bytes
    // are written; this proves the guard without a 512MB allocation.
    let big = library.join("big.wav");
    let big_len = hefty_search::media::MAX_BODY_BYTES + 1;
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(big_len as u64).unwrap();
    drop(f);
    let canon = big.canonicalize().unwrap();
    let id = hefty_search::store::record_id(&canon);
    let state2 = {
        let s = AppState::open_for_test(dir.path().join("index2"), dir.path().join("models"), 0xED)
            .unwrap();
        s.store.add_folder("rfolder", &library).unwrap();
        s.store
            .upsert_record(
                &id,
                &audio_meta(big_len as i64),
                &audio_secret(canon.to_str().unwrap(), 60.0, big_len as i64),
                None,
                None,
            )
            .unwrap();
        s.refresh_index().unwrap();
        s
    };
    let big_url = hefty_search::media::media_url(&id);
    let resp = hefty_search::media::serve_media(&state2.store, &req("GET", &big_url, None));
    assert_eq!(
        resp.status().as_u16(),
        413,
        "an oversized body must fail truthfully, not truncate"
    );

    // The normal small file still works, so the cap did not break it.
    assert_eq!(
        hefty_search::media::serve_media(&state.store, &req("GET", &url, None))
            .status()
            .as_u16(),
        200
    );
}

/// Unknown ids, revoked folders, unsupported kinds and malformed requests are
/// refused with a bounded error that leaks no path.
#[test]
fn protocol_refuses_untrusted_requests_without_leaking_paths() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (_, original) = write_wav(&library);
    let (state, rid) = seeded(dir.path(), &library, original.len() as i64);

    // An invented id that is well formed but unknown.
    let ghost = hefty_search::media::media_url(&hefty_search::store::Store::occurrence_id(
        "r0000000000000000",
        0,
    ));
    assert_eq!(
        hefty_search::media::serve_media(&state.store, &req("GET", &ghost, None))
            .status()
            .as_u16(),
        404
    );

    // An occurrence ordinal that does not exist.
    let oob =
        hefty_search::media::media_url(&hefty_search::store::Store::occurrence_id(&rid, 9999));
    assert_eq!(
        hefty_search::media::serve_media(&state.store, &req("GET", &oob, None))
            .status()
            .as_u16(),
        404
    );

    // A hostile id cannot be smuggled through the URL.
    for bad in ["..%2F..%2Fetc%2Fpasswd", "r1%23-1", "%00", "a%2Fb"] {
        let e = hefty_search::media::serve_media(
            &state.store,
            &req("GET", &format!("hefty-media://localhost/{bad}"), None),
        );
        let status = e.status().as_u16();
        assert!(status == 400 || status == 404, "{bad:?} -> {status}");
        let leaked = String::from_utf8_lossy(e.body()).to_string();
        assert!(
            !leaked.contains("/library") && !leaked.contains("/tmp") && !leaked.contains(FIXTURE),
            "an error body leaked a path: {leaked}"
        );
    }

    // A wrong host or scheme is not this protocol.
    for target in [
        "hefty-media://evil.example/r1",
        "http://localhost/r1",
        "hefty-media://localhost/",
    ] {
        let e = hefty_search::media::serve_media(&state.store, &req("GET", target, None));
        let status = e.status().as_u16();
        assert!(status == 400 || status == 404, "{target} -> {status}");
    }

    // After the folder is removed the bytes are no longer served.
    let ok_url =
        hefty_search::media::media_url(&hefty_search::store::Store::occurrence_id(&rid, 0));
    assert_eq!(
        hefty_search::media::serve_media(&state.store, &req("GET", &ok_url, None))
            .status()
            .as_u16(),
        200
    );
    hefty_search::commands::remove_folder_impl(&state, "rfolder".to_string()).unwrap();
    state.refresh_index().unwrap();
    assert_eq!(
        hefty_search::media::serve_media(&state.store, &req("GET", &ok_url, None))
            .status()
            .as_u16(),
        404,
        "removing the folder must revoke byte serving"
    );
}

/// The source must be unchanged by serving, and a range must match the original
/// exactly rather than merely being plausible.
#[test]
fn served_ranges_match_the_original_bytes_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (source, original) = write_wav(&library);
    let (state, rid) = seeded(dir.path(), &library, original.len() as i64);
    let url = hefty_search::media::media_url(&hefty_search::store::Store::occurrence_id(&rid, 0));

    let n = original.len();
    for (hdr, start, end) in [
        ("bytes=0-63", 0usize, 64usize),
        ("bytes=4000-", 4000, n),
        ("bytes=-16", n - 16, n),
        ("bytes=0-", 0, n),
    ] {
        let r = hefty_search::media::serve_media(&state.store, &req("GET", &url, Some(hdr)));
        assert_eq!(r.status().as_u16(), 206, "{hdr}");
        assert_eq!(
            r.body(),
            &original[start..end],
            "{hdr} body must equal the original slice"
        );
        assert_eq!(
            header(&r, "content-range").as_deref(),
            Some(format!("bytes {}-{}/{}", start, end - 1, n).as_str()),
            "{hdr} must report the exact range"
        );
    }

    // An unsatisfiable range is refused with the file's real length.
    let unsat =
        hefty_search::media::serve_media(&state.store, &req("GET", &url, Some("bytes=99999999-")));
    assert_eq!(unsat.status().as_u16(), 416);
    assert_eq!(
        header(&unsat, "content-range").as_deref(),
        Some(format!("bytes */{n}").as_str())
    );

    // Malformed and multi-range are refused rather than guessed at.
    for bad in ["bytes=abc", "bytes=10-5", "bytes=0-1,3-4"] {
        let r = hefty_search::media::serve_media(&state.store, &req("GET", &url, Some(bad)));
        assert!(
            r.status().as_u16() == 400 || r.status().as_u16() == 416,
            "{bad:?} -> {}",
            r.status().as_u16()
        );
    }

    // Only GET and HEAD. Anything else is refused, and no CORS header is present
    // on any response.
    let post = hefty_search::media::serve_media(&state.store, &req("POST", &url, None));
    assert_eq!(post.status().as_u16(), 405);
    for resp in [
        hefty_search::media::serve_media(&state.store, &req("GET", &url, None)),
        post,
    ] {
        for name in [
            "access-control-allow-origin",
            "access-control-allow-headers",
        ] {
            assert!(
                header(&resp, name).is_none(),
                "{name} must never be emitted: it can only widen access"
            );
        }
    }

    // An Origin naming something else is refused; our own origin is not refused
    // for that reason alone.
    let hostile = hefty_search::media::serve_media(
        &state.store,
        &req_from_origin("GET", &url, "https://evil.example"),
    );
    assert_eq!(
        hostile.status().as_u16(),
        403,
        "an unapproved origin must be refused"
    );
    assert_eq!(
        hefty_search::media::serve_media(
            &state.store,
            &req_from_origin("GET", &url, "tauri://localhost")
        )
        .status()
        .as_u16(),
        200,
        "this app's own webview origin must still serve"
    );
    assert_eq!(
        std::fs::read(&source).unwrap(),
        original,
        "serving must not modify the source"
    );
}

/// The fixture bug must stay fixed: a record whose stored path is the library
/// DIRECTORY is refused, because that guard is what denied it before. Fixing the
/// fixture must not have weakened the guard.
#[test]
fn a_record_pointing_at_a_directory_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    let (_, original) = write_wav(&library);
    let state =
        AppState::open_for_test(dir.path().join("index"), dir.path().join("models"), 0xED).unwrap();
    state.store.add_folder("rfolder", &library).unwrap();
    let canonical = library.canonicalize().unwrap();
    let rid = hefty_search::store::record_id(&canonical);
    state
        .store
        .upsert_record(
            &rid,
            &audio_meta(original.len() as i64),
            &audio_secret(canonical.to_str().unwrap(), 8.76, original.len() as i64),
            None,
            None,
        )
        .unwrap();
    state.refresh_index().unwrap();

    let url = hefty_search::media::media_url(&rid);
    let r = hefty_search::media::serve_media(&state.store, &req("GET", &url, None));
    assert_eq!(
        r.status().as_u16(),
        404,
        "a directory must never be served as media"
    );
    // The refusal body is the fixed short message, never any part of the source.
    let body = r.body();
    assert!(body.len() < 512, "a refusal body must stay bounded");
    assert!(
        !body.starts_with(&original[..64]) && !body.windows(2).any(|w| w == b"RI"),
        "a refusal must not carry source bytes"
    );
    assert!(
        !String::from_utf8_lossy(body).contains(FIXTURE),
        "a refusal must not name the file"
    );
}

// ---- small helpers -------------------------------------------------------

/// A REAL `http::Request`, exactly the type the registered handler receives.
fn req(method: &str, url: &str, range: Option<&str>) -> tauri::http::Request<Vec<u8>> {
    let mut b = tauri::http::Request::builder().method(method).uri(url);
    if let Some(r) = range {
        b = b.header("Range", r);
    }
    b.body(Vec::new()).expect("a valid request must build")
}

/// The same request with an `Origin`, as a webview may send.
fn req_from_origin(method: &str, url: &str, origin: &str) -> tauri::http::Request<Vec<u8>> {
    tauri::http::Request::builder()
        .method(method)
        .uri(url)
        .header("Origin", origin)
        .body(Vec::new())
        .expect("a valid request must build")
}

/// The one header a `MediaHttpError` carries.
fn header_of_err(e: &hefty_search::media::MediaHttpError, name: &str) -> Option<String> {
    if name.eq_ignore_ascii_case("content-range") {
        return e.content_range.clone();
    }
    None
}

fn header(resp: &tauri::http::Response<Vec<u8>>, name: &str) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}
