//! SPIKE, not a third guess in the old loop.
//!
//! One constant topology, one question: does the byte-serving path refuse
//! because the *guard* is wrong, or because the *fixture* put a directory where
//! a regular file belongs?
//!
//! Side A is the EXISTING fixture shape, reproduced literally: the record's
//! stored path is the canonical LIBRARY DIRECTORY, while the bytes on disk live
//! at `library/clip.wav`. Expected outcome: denied, 404.
//!
//! Side B is the same bytes, the same folder root, the same opaque id shape,
//! the same request URL shape, with ONE difference: the record stores the actual
//! FILE's canonical path. Expected outcome: 200, byte equal.
//!
//! Nothing in production is changed by this file. Every decision the real
//! receiver makes is re-derived here from the same public inputs the receiver
//! reads (store rows, live roots, `resolve_indexed`, `fs::metadata`), so the log
//! shows which guard fired rather than merely that a 404 came back.
//!
//! No personal paths and no source contents are logged: only shapes, booleans,
//! lengths and status codes.

use hefty_search::state::AppState;
use hefty_search::store::{OccurrenceSecret, RecordMeta, RecordSecret, RecordState};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Repo root, so every artifact this spike writes stays inside the lease.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
}

fn spike_dir() -> PathBuf {
    repo_root().join(".local/protocol-spike")
}

/// A stable, project-local scratch root. Deliberately NOT `std::env::temp_dir`:
/// the topology must stay constant, and canonicalization must not be perturbed
/// by the `/var -> /private/var` rewrite macOS applies to system temp dirs.
fn scratch() -> PathBuf {
    let d = spike_dir().join("tmp");
    std::fs::create_dir_all(&d).expect("scratch root");
    d
}

/// Append one decision line and flush immediately, so a killed run still leaves
/// the evidence it produced up to that point.
fn log(line: &str) {
    let path = spike_dir().join("spike.log");
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .expect("spike log");
    writeln!(f, "{line}").expect("spike log write");
    f.flush().expect("spike log flush");
}

/// The real, codec-validated WAV. Byte-equality against this untouched source
/// is the acceptance evidence; it is never modified in place.
const FIXTURE_NAME: &str = "audio-001.wav";
const FIXTURE_SIZE: usize = 280_444;

fn copy_real_wav(dest: &Path) -> Vec<u8> {
    let src = repo_root().join(".local/media-fixture").join(FIXTURE_NAME);
    let bytes = std::fs::read(&src)
        .unwrap_or_else(|e| panic!("fixture {} unreadable: {e:?}", FIXTURE_NAME));
    assert_eq!(
        bytes.len(),
        FIXTURE_SIZE,
        "fixture size drifted from the manifest"
    );
    assert_eq!(
        &bytes[0..4],
        b"RIFF",
        "fixture must be a real RIFF container"
    );
    assert_eq!(
        &bytes[8..12],
        b"WAVE",
        "fixture must be a real WAVE container"
    );
    std::fs::create_dir_all(dest).expect("clip dir");
    let out = dest.join(FIXTURE_NAME);
    std::fs::write(&out, &bytes).expect("copy fixture");
    // Byte-for-byte against the untouched source. A hash crate is not a
    // dependency of this crate, so equality against the source bytes is the
    // stronger assertion anyway: it is the exact byte-level manifest claim.
    assert_eq!(
        std::fs::read(&out).unwrap(),
        bytes,
        "copied fixture must equal the source byte for byte"
    );
    bytes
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

fn audio_secret(path: &str, name: &str, ext: &str, _size: i64) -> RecordSecret {
    RecordSecret {
        path: path.to_string(),
        name: name.to_string(),
        extension: ext.to_string(),
        text: String::new(),
        width: None,
        height: None,
        timestamp_seconds: Some(14.0),
        ocr: false,
        warning: None,
    }
}

/// Insert one indexed record plus one timed occurrence under `state`.
fn insert(state: &AppState, path: &Path, name: &str, ext: &str, size: i64) -> String {
    let canonical = path.canonicalize().expect("canonical path");
    let rid = hefty_search::store::record_id(&canonical);
    state
        .store
        .upsert_record(
            &rid,
            &audio_meta(size),
            &audio_secret(canonical.to_str().unwrap(), name, ext, size),
            None,
            None,
        )
        .expect("upsert");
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
        .expect("save occurrences");
    rid
}

/// Re-derive, from the same public inputs `serve_media` reads, which guard would
/// fire. Returns a short token; never a path.
fn guard_token(state: &AppState, id: &str) -> String {
    let split = id.split_once('#');
    let rid = match split {
        Some((r, _)) => r.to_string(),
        None => id.to_string(),
    };
    let records = match state.store.load_all() {
        Ok((r, _)) => r,
        Err(_) => return "load_all_failed".into(),
    };
    let record = match records.into_iter().find(|r| r.id == rid) {
        Some(r) => r,
        None => return "no_such_record".into(),
    };
    if record.meta.state != RecordState::Indexed {
        return "state_not_indexed".into();
    }
    if !matches!(
        record.meta.kind,
        hefty_search::model::MediaKind::Audio | hefty_search::model::MediaKind::Video
    ) {
        return "kind_not_media".into();
    }
    if let Some((_, ordinal_text)) = split {
        let occs = match state.store.load_occurrences() {
            Ok((o, _)) => o,
            Err(_) => return "load_occurrences_failed".into(),
        };
        let ordinal: u32 = match ordinal_text.parse() {
            Ok(o) => o,
            Err(_) => return "ordinal_unparsable".into(),
        };
        match occs
            .iter()
            .find(|o| o.record_id == rid && o.ordinal == ordinal)
        {
            Some(o) if o.start_seconds.is_finite() => {}
            Some(_) => return "occurrence_not_finite".into(),
            None => return "no_such_occurrence".into(),
        }
    }
    let roots = match state.roots() {
        Ok(r) => r,
        Err(_) => return "roots_failed".into(),
    };
    let resolved = match hefty_search::actions::resolve_indexed(&record.secret.path, &roots) {
        Ok(p) => p,
        Err(_) => return "outside_selected_roots".into(),
    };
    match std::fs::metadata(&resolved) {
        Err(_) => "metadata_failed".into(),
        Ok(m) if !m.is_file() => {
            // The guard that turns a directory record into a 404. This is the
            // decision the hypothesis says Side A hits.
            "record_path_not_a_regular_file".into()
        }
        Ok(_) => "would_serve".into(),
    }
}

fn decision(state: &AppState, id: &str) -> (String, u16, usize) {
    let url = hefty_search::media::media_url(id);
    let resp = hefty_search::media::serve_media(&state.store, &req("GET", &url, None));
    let status = resp.status().as_u16();
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .to_string();
    let len = resp.body().len();
    let guard = guard_token(state, id);
    log(&format!(
        "id_shape={} guard={guard} status={status} content_type={ct} body_len={len}",
        if id.contains('#') { "timed" } else { "plain" }
    ));
    (guard, status, len)
}

fn req(method: &str, url: &str, range: Option<&str>) -> tauri::http::Request<Vec<u8>> {
    let mut b = tauri::http::Request::builder().method(method).uri(url);
    if let Some(r) = range {
        b = b.header("Range", r);
    }
    b.body(Vec::new()).expect("valid request")
}

fn header(resp: &tauri::http::Response<Vec<u8>>, name: &str) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// Production-registration probe.
///
/// A real `MockRuntime` app is not available here: it needs tauri's `test`
/// feature, and `src-tauri/Cargo.toml` is not in this lane's owned paths. So this
/// probe is deliberately weak and says so: it reads the compiled-in source of
/// `lib.rs` and asserts the registration exists, names the same scheme constant
/// the tests exercise, and calls the same `serve_media` the tests exercised. It
/// proves the wiring is present, not that an OS webview resolves the scheme.
///
/// What IS proven by compilation elsewhere: `register_asynchronous_uri_scheme_protocol`
/// accepts this exact closure shape against tauri 2.12.1.
#[test]
fn production_registers_the_same_scheme_and_the_same_helper() {
    let lib = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
        .expect("lib.rs must be readable");
    // Compared with whitespace collapsed, because rustfmt reflows this call and
    // a formatting change is not a behaviour change.
    let flat: String = lib.split_whitespace().collect::<Vec<_>>().join(" ");
    let registers = flat.contains("register_asynchronous_uri_scheme_protocol(")
        && flat.contains("media::MEDIA_SCHEME,");
    assert!(
        registers,
        "the production builder must register the media scheme on the same constant the tests use"
    );
    // The callback body used to call `serve_media` directly. It now calls
    // `dispatch_media`, which admits before spawning and then calls the same
    // `serve_media` the tests exercise. Both names are pinned, so neither a
    // removal of the dispatcher nor a fork of the serving core can pass this.
    assert!(
        flat.contains("media::dispatch_media( &media_store,")
            || flat.contains("media::dispatch_media(&media_store,"),
        "production must call the shared bounded dispatcher, not its own copy"
    );
    assert!(
        flat.contains("media::dispatch_media"),
        "the dispatcher seam must remain reachable from the registration"
    );
    // No port, no listener, no daemon: byte serving stays in-process.
    for forbidden in ["TcpListener", "std::net::", "bind("] {
        assert!(
            !lib.contains(forbidden),
            "the media path must not open a socket, found {forbidden}"
        );
    }
    let conf =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json"))
            .expect("tauri.conf.json must be readable");
    assert!(
        conf.contains("media-src"),
        "the CSP must name media-src explicitly"
    );
    assert!(
        conf.contains("hefty-media:") && conf.contains("hefty-media.localhost"),
        "media-src must allow the custom scheme and the Windows mapped origin"
    );
    for forbidden in ["media-src 'self' *", "media-src *", "file:", "unsafe-eval"] {
        assert!(
            !conf.contains(forbidden),
            "media-src must not widen to {forbidden}"
        );
    }
    log("production_registration_probe=source-level only (MockRuntime unavailable)");
}

/// The spike proper: one topology, side A beside side B, plus every control.
#[test]
fn spike_side_a_directory_record_vs_side_b_real_file_same_bytes() {
    let scratch = scratch();
    // A fixed sub-root keeps the topology identical between runs while staying
    // out of the way of any other lane's artifacts.
    let case = scratch.join(format!("spike-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&case);
    std::fs::create_dir_all(&case).expect("case dir");
    let library = case.join("library");
    let outside = case.join("outside");
    let original = copy_real_wav(&library);

    // A sibling folder OUTSIDE the selected root holds an identical copy, so the
    // "outside is denied" control has real bytes behind it.
    std::fs::create_dir_all(&outside).expect("outside dir");
    std::fs::write(outside.join(FIXTURE_NAME), &original).expect("outside copy");

    // One state, one selected root, three records. Only the stored paths differ.
    let state =
        AppState::open_for_test(case.join("index"), case.join("models"), 0xED).expect("state");
    state.store.add_folder("rfolder", &library).expect("folder");

    let dir_rid = insert(&state, &library, "library", "wav", original.len() as i64);
    let file_rid = insert(
        &state,
        &library.join(FIXTURE_NAME),
        FIXTURE_NAME,
        "wav",
        original.len() as i64,
    );
    let out_rid = insert(
        &state,
        &outside.join(FIXTURE_NAME),
        FIXTURE_NAME,
        "wav",
        original.len() as i64,
    );
    state.refresh_index().expect("refresh");

    log("== spike start: constant topology, one root, three records ==");

    // SIDE A: the existing fixture shape. Stored path is the library DIRECTORY.
    let (guard_a, status_a, len_a) = decision(
        &state,
        &hefty_search::store::Store::occurrence_id(&dir_rid, 0),
    );

    assert_eq!(
        status_a, 404,
        "a record whose stored path is a directory must stay denied; guard said {guard_a}"
    );
    assert!(
        len_a < 512,
        "a denial body must stay bounded, got {len_a} bytes"
    );
    // The denial text is the fixed refusal, not any prefix of the source.
    let dir_body = {
        let id = hefty_search::store::Store::occurrence_id(&dir_rid, 0);
        let url = hefty_search::media::media_url(&id);
        let r = hefty_search::media::serve_media(&state.store, &req("GET", &url, None));
        r.body().clone()
    };
    assert!(
        !dir_body.starts_with(&original[..64]) && dir_body.len() < 512,
        "a denial must not carry source bytes"
    );
    assert_eq!(
        guard_a, "record_path_not_a_regular_file",
        "Side A must be denied by the regular-file guard, not by something incidental"
    );
    log(&format!(
        "side_a=denied_guard={guard_a} hypothesis=CONFIRMED_FOR_SIDE_A"
    ));

    // SIDE B: same bytes, same root, same id shape, stored path is the FILE.
    let b_id = hefty_search::store::Store::occurrence_id(&file_rid, 0);
    let (guard_b, status_b, len_b) = decision(&state, &b_id);
    assert_eq!(guard_b, "would_serve", "Side B must pass every guard");
    assert_eq!(
        status_b, 200,
        "a valid regular file inside a selected root must serve 200"
    );
    assert_eq!(len_b, original.len(), "Side B must return the whole file");

    // Same-input-two-ways byte equality, and the response is the real codec
    // container rather than an arbitrary byte blob.
    let url_b = hefty_search::media::media_url(&b_id);
    let full = hefty_search::media::serve_media(&state.store, &req("GET", &url_b, None));
    assert_eq!(full.status().as_u16(), 200);
    assert_eq!(full.body().len(), original.len());
    assert_eq!(
        full.body().as_slice(),
        &original,
        "served bytes must equal the source exactly"
    );
    assert_eq!(&full.body()[0..4], b"RIFF");
    assert_eq!(header(&full, "accept-ranges").as_deref(), Some("bytes"));

    // HEAD: truthful length, no body, no allocation of the payload.
    let head = hefty_search::media::serve_media(&state.store, &req("HEAD", &url_b, None));
    assert_eq!(head.status().as_u16(), 200);
    assert!(head.body().is_empty(), "HEAD must not return a body");
    assert_eq!(
        header(&head, "content-length").as_deref(),
        Some(original.len().to_string().as_str())
    );

    // A bounded range: 206 with an exact Content-Range and exact bytes.
    let range =
        hefty_search::media::serve_media(&state.store, &req("GET", &url_b, Some("bytes=0-1023")));
    assert_eq!(range.status().as_u16(), 206);
    assert_eq!(range.body().as_slice(), &original[0..1024]);
    assert_eq!(
        header(&range, "content-range").as_deref(),
        Some(format!("bytes 0-1023/{}", original.len()).as_str())
    );
    assert_eq!(header(&range, "content-length").as_deref(), Some("1024"));

    // Unsatisfiable range: 416 with bytes */len.
    let unsat = hefty_search::media::serve_media(
        &state.store,
        &req("GET", &url_b, Some("bytes=99999999-")),
    );
    assert_eq!(unsat.status().as_u16(), 416);
    assert_eq!(
        header(&unsat, "content-range").as_deref(),
        Some(format!("bytes */{}", original.len()).as_str())
    );
    log("side_b=served_200 head_ok range_206 ok range_416 ok");

    // The producer and the consumer must agree on the same source URI: the URL
    // `get_preview` hands the renderer is the URL the handler must serve.
    let preview = hefty_search::commands::get_preview_impl(&state, b_id.clone()).expect("preview");
    let preview_url = preview.local_url.expect("audio preview carries a url");
    assert_eq!(
        preview_url, url_b,
        "preview must hand out the canonical media URL"
    );
    assert!(
        !preview_url.contains('#'),
        "the occurrence separator must stay percent-encoded"
    );
    let decoded = hefty_search::media::decode_media_id_from_url(&preview_url).expect("decode");
    assert_eq!(
        decoded, b_id,
        "preview URL must decode to the same occurrence"
    );
    assert_eq!(
        hefty_search::media::serve_media(&state.store, &req("GET", &preview_url, None))
            .status()
            .as_u16(),
        200,
        "the exact URL get_preview hands out must serve"
    );
    log("producer_consumer_same_url=ok");

    // CONTROL: identical bytes outside the selected root are denied.
    let out_id = hefty_search::store::Store::occurrence_id(&out_rid, 0);
    let (guard_out, status_out, _) = decision(&state, &out_id);
    assert_eq!(
        status_out, 404,
        "bytes outside the selected root must stay denied"
    );
    assert_eq!(guard_out, "outside_selected_roots");

    // CONTROL: an ordinal that does not exist is denied.
    let oob = hefty_search::store::Store::occurrence_id(&file_rid, 9999);
    let (guard_oob, status_oob, _) = decision(&state, &oob);
    assert_eq!(status_oob, 404);
    assert_eq!(guard_oob, "no_such_occurrence");

    // CONTROL: the directory record is still denied after the root is dropped.
    let file_url = url_b.clone();
    hefty_search::commands::remove_folder_impl(&state, "rfolder".to_string())
        .expect("remove folder");
    state.refresh_index().expect("refresh");
    let (guard_rev, status_rev, _) = decision(&state, &b_id);
    assert_eq!(
        status_rev, 404,
        "removing the folder must revoke byte serving immediately"
    );
    // `remove_folder_impl` also drops the folder's records, so the id stops
    // resolving before it even reaches the root check. Both reasons are a
    // revocation; what matters is that neither serves bytes.
    assert!(
        guard_rev == "outside_selected_roots" || guard_rev == "no_such_record",
        "revocation must be refused at the boundary, not served: {guard_rev}"
    );
    log(&format!("folder_revoked=ok guard={guard_rev}"));
    let _ = file_url;

    log("== spike end: side A denied by regular-file guard, side B served, controls held ==");
}

/// Falsifier for the canonicalization half of the hypothesis: a root that was
/// NOT stored canonical must behave identically to the canonical one. If these
/// disagree, the bug is in root canonicalization; if they agree, the guard is
/// sound and only the fixture was wrong.
#[test]
fn spike_noncanonical_root_serves_identically_to_canonical_root() {
    let case = scratch().join(format!("spike-canon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&case);
    std::fs::create_dir_all(&case).expect("case dir");
    let library = case.join("library");
    let original = copy_real_wav(&library);

    // A symlink to the same directory: the only difference between the two
    // states below is how the root was registered.
    let alias = case.join("alias");
    std::os::unix::fs::symlink(&library, &alias).expect("symlink");

    let mut states = Vec::new();
    for tag in ["canon", "alias"] {
        let d = case.join(tag);
        std::fs::create_dir_all(&d).expect("state dir");
        let root = if tag == "canon" {
            library.canonicalize().expect("canon root")
        } else {
            alias.clone()
        };
        let s = AppState::open_for_test(d.join("index"), d.join("models"), 0xED).expect("state");
        s.store.add_folder("rfolder", &root).expect("folder");
        let rid = insert(
            &s,
            &library.join(FIXTURE_NAME),
            FIXTURE_NAME,
            "wav",
            original.len() as i64,
        );
        s.refresh_index().expect("refresh");
        states.push((tag, s, hefty_search::store::Store::occurrence_id(&rid, 0)));
    }

    let mut outcomes = Vec::new();
    for (tag, s, id) in &states {
        let url = hefty_search::media::media_url(id);
        let r = hefty_search::media::serve_media(&s.store, &req("GET", &url, None));
        let row = (
            *tag,
            r.status().as_u16(),
            r.body().len(),
            guard_token(s, id),
        );
        log(&format!(
            "root_{tag}: status={} len={} guard={}",
            row.1, row.2, row.3
        ));
        outcomes.push(row);
    }

    assert_eq!(outcomes[0].1, 200, "canonical root must serve");
    assert_eq!(outcomes[0].2, original.len());
    assert_eq!(
        (outcomes[0].1, outcomes[0].2, outcomes[0].3.clone()),
        (outcomes[1].1, outcomes[1].2, outcomes[1].3.clone()),
        "a non-canonical root must yield the SAME allow outcome: canonicalization is not the bug"
    );
}

/// The URL producer must emit the form the running platform actually resolves,
/// and the consumer must accept it. On this machine that is the custom-scheme
/// `hefty-media://localhost/...`; on Windows the same producer must emit the
/// mapped `http://hefty-media.localhost/...` instead.
#[test]
fn the_produced_url_is_the_form_this_platform_resolves() {
    let id = "r0123456789abcdef#3";
    let url = hefty_search::media::media_url(id);
    let expected_prefix = if cfg!(windows) {
        "http://hefty-media.localhost/"
    } else {
        "hefty-media://localhost/"
    };
    assert!(
        url.starts_with(expected_prefix),
        "on this target the producer must emit {expected_prefix}, got {url}"
    );
    assert!(
        url.contains("%23"),
        "the occurrence separator must stay encoded"
    );
    assert_eq!(
        hefty_search::media::decode_media_id_from_url(&url).as_deref(),
        Some(id),
        "the emitted URL must decode back to the exact id"
    );
    log(&format!(
        "platform_url_prefix={expected_prefix} round_trip=ok"
    ));
}
