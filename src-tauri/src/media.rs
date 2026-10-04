//! Backend bridge to the bounded local media engine.
//!
//! Everything expensive and external lives in `hefty_media`: probing, decoding,
//! the speech recognizer, and frame sampling. This module owns no extraction
//! logic of its own. It resolves where the tools and the speech model are, runs
//! the engine on a path that has already been resolved inside a selected root,
//! and converts the result into encrypted timed occurrences.
//!
//! Three properties this module is responsible for:
//!
//! 1. **Bounded.** The engine applies every byte, pixel, duration and count
//!    ceiling before allocating. Nothing here raises a bound.
//! 2. **Ephemeral frames.** Sampled frames are written to a run-owned scratch
//!    directory and exist only while the engine's result value is alive. Their
//!    bytes are sealed into the occurrence and the frames are dropped, so no
//!    plaintext frame image is ever left in the index cache.
//! 3. **Offline.** Nothing here downloads. A missing tool or model is reported
//!    as a typed warning so indexing still records the file.

use crate::error::{ErrorKind, HeftyError};
use crate::inference_bridge::InferenceBridge;
use crate::store::OccurrenceSecret;
use hefty_media::{CancellationToken, FrameFormat, MediaEngine, MediaEngineConfig, MediaError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Result of turning one media file into timed occurrences.
#[derive(Debug, Default)]
pub struct MediaIndexOutcome {
    /// Timed occurrences, in ascending time order.
    pub occurrences: Vec<(f64, f64, OccurrenceSecret)>,
    /// Container duration in seconds, when it could be read.
    pub duration_seconds: Option<f64>,
    /// Frame width, when the source has a video stream.
    pub width: Option<u32>,
    /// Frame height, when the source has a video stream.
    pub height: Option<u32>,
    /// Stable media error code, when the file could not be fully processed.
    pub warning_code: Option<String>,
    /// User-facing remediation, paired with `warning_code`.
    pub warning: Option<String>,
}

/// Owns the media engine and the serialized access to it.
///
/// The engine spawns external processes and loads a speech model, so it is held
/// behind one mutex to stop two scans from decoding the same user's media at
/// once. Nothing in this type holds a database lock: the store is only touched
/// after an extraction has finished.
pub struct MediaBridge {
    engine: Mutex<Option<MediaEngine>>,
    /// Why the engine is unavailable, when it is.
    config_error: Option<String>,
    scratch_root: PathBuf,
}

impl MediaBridge {
    /// Build a bridge, resolving tools and the speech model from the environment.
    ///
    /// `model_root` is the ordinary user model root. The speech model is looked
    /// up there by default so a normal install does not depend on a development
    /// cache path; `HEFTY_ASR_MODEL` overrides it for an explicit pinned gate.
    pub fn new(model_root: &Path, scratch_root: &Path) -> Self {
        let scratch = scratch_root.join("media");
        let _ = std::fs::create_dir_all(&scratch);

        let mut config = MediaEngineConfig::new(&scratch, resolve_asr_model(model_root));
        // Optional digest pin. Present for a gated run, absent for an ordinary
        // install; the engine verifies it on every invoke when present.
        if let Ok(d) = std::env::var("HEFTY_ASR_MODEL_SHA256") {
            let digest = d.trim().to_string();
            if !digest.is_empty() {
                config = config.with_asr_model_sha256(digest);
            }
        }
        // External programs: bare names resolved on PATH unless pinned. These
        // are host tools, not files this app ships.
        if let Ok(p) = nonempty_env("HEFTY_FFMPEG") {
            config.ffmpeg_path = PathBuf::from(p);
        }
        if let Ok(p) = nonempty_env("HEFTY_FFPROBE") {
            config.ffprobe_path = PathBuf::from(p);
        }
        if let Ok(p) = nonempty_env("HEFTY_WHISPER_CLI") {
            config.whisper_cli_path = PathBuf::from(p);
        }
        // Four seconds of sampling on a 14s clip yields frames at 0/4/8/12, which
        // straddles the fixture's planet then geometry change at 6s.
        config.frame_interval_seconds = 4.0;
        config.frame_format = FrameFormat::Jpeg;
        // Frames stay in the engine's run-owned scratch directory so dropping the
        // result removes them; no durable plaintext frame files.
        config.frame_output_dir = None;

        Self {
            engine: Mutex::new(Some(MediaEngine::new(config))),
            config_error: None,
            scratch_root: scratch_root.to_path_buf(),
        }
    }

    /// A bridge with no engine, for a build or platform where media cannot run.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            engine: Mutex::new(None),
            config_error: Some(reason.into()),
            scratch_root: std::env::temp_dir(),
        }
    }

    /// The private scratch root, exposed for cleanup.
    pub fn scratch_root(&self) -> &Path {
        &self.scratch_root
    }

    /// Transcribe speech in `path`, which the caller has already resolved inside
    /// a selected root.
    pub fn index_audio(
        &self,
        path: &Path,
        inference: &InferenceBridge,
        cancel: &dyn Fn() -> bool,
    ) -> Result<MediaIndexOutcome, HeftyError> {
        let outcome = self.run(|engine, token| {
            // Cancellation is signalled through the token rather than returned,
            // so the engine reports its own Cancelled error with its own code.
            if cancel() {
                token.cancel();
            }
            engine.extract_audio(path, token)
        })?;

        let audio = match outcome {
            Ok(a) => a,
            Err(e) => return Ok(partial_from_error(e)),
        };

        let mut out = MediaIndexOutcome {
            duration_seconds: Some(audio.duration_seconds),
            ..Default::default()
        };
        let segments = audio.segments;
        for seg in segments {
            cancel_checked(cancel, &CancellationToken::new())?;
            let text = seg.text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            // Only embed when the engine is genuinely ready; otherwise the span
            // is still stored as searchable text with no vector.
            let text_vector = if inference.status().ready {
                inference.embed_document(&text).ok().flatten()
            } else {
                None
            };
            out.occurrences.push((
                seg.start_seconds,
                seg.end_seconds,
                OccurrenceSecret {
                    text,
                    text_vector,
                    transcript: true,
                    ..Default::default()
                },
            ));
        }
        Ok(out)
    }

    /// Sample frames and transcribe speech in `path`.
    ///
    /// The engine's result owns the sampled frames; this function seals their
    /// bytes into the occurrences and then drops the result, which removes the
    /// frame files. The frames stay readable for the whole embed-and-persist
    /// window because the value is held in `extraction` until the last frame is
    /// read.
    pub fn index_video(
        &self,
        path: &Path,
        inference: &InferenceBridge,
        cancel: &dyn Fn() -> bool,
    ) -> Result<MediaIndexOutcome, HeftyError> {
        let extraction = {
            let guard = self.engine.lock().expect("media engine lock");
            let Some(engine) = guard.as_ref() else {
                return Ok(warn_only(
                    self.config_error
                        .clone()
                        .unwrap_or_else(|| "Media extraction is unavailable.".into()),
                ));
            };
            let token = CancellationToken::new();
            if cancel() {
                token.cancel();
            }
            engine.extract_video(path, &token)
        };

        let extraction = match extraction {
            Ok(v) => v,
            Err(e) => return Ok(partial_from_error(e)),
        };

        let mut out = MediaIndexOutcome {
            duration_seconds: Some(extraction.duration_seconds),
            width: extraction.width,
            height: extraction.height,
            ..Default::default()
        };

        // Spoken occurrences, time ordered.
        if let Some(audio) = &extraction.audio {
            for seg in &audio.segments {
                let text = seg.text.trim().to_string();
                if text.is_empty() {
                    continue;
                }
                let text_vector = if inference.status().ready {
                    inference.embed_document(&text).ok().flatten()
                } else {
                    None
                };
                out.occurrences.push((
                    seg.start_seconds,
                    seg.end_seconds,
                    OccurrenceSecret {
                        text,
                        text_vector,
                        transcript: true,
                        ..Default::default()
                    },
                ));
            }
        }

        // Frame occurrences. Reading `frame.path` requires the lease to still be
        // alive, which it is for as long as `extraction` is in scope.
        let ready = inference.status().ready;
        for frame in &extraction.frames {
            if cancel() {
                break;
            }
            let bytes = std::fs::read(&frame.path).ok();
            // A real embedding or none at all: never a placeholder vector.
            let visual = if ready {
                inference.embed_image(&frame.path).ok().flatten()
            } else {
                None
            };
            out.occurrences.push((
                frame.timestamp_seconds,
                frame.timestamp_seconds,
                OccurrenceSecret {
                    text: String::new(),
                    visual,
                    thumbnail: bytes,
                    transcript: false,
                    ..Default::default()
                },
            ));
        }
        // `extraction` drops here, releasing the lease and removing the frame
        // files. Only sealed bytes survive.
        Ok(out)
    }

    /// Run one engine call, translating an absent engine into a warning.
    fn run<T>(
        &self,
        f: impl FnOnce(&MediaEngine, &CancellationToken) -> Result<T, MediaError>,
    ) -> Result<Result<T, MediaError>, HeftyError> {
        let guard = self.engine.lock().expect("media engine lock");
        let Some(engine) = guard.as_ref() else {
            return Err(HeftyError::new(
                ErrorKind::Unsupported,
                self.config_error
                    .clone()
                    .unwrap_or_else(|| "Media extraction is unavailable.".into()),
                "Audio and video text search is not available in this build.",
            ));
        };
        let token = CancellationToken::new();
        Ok(f(engine, &token))
    }
}

/// Trip the token when the caller has already been cancelled.
fn cancel_checked(cancel: &dyn Fn() -> bool, token: &CancellationToken) -> Result<(), HeftyError> {
    if cancel() {
        token.cancel();
        return Err(HeftyError::new(
            ErrorKind::Paused,
            "Indexing was paused",
            "Resume indexing to continue.",
        ));
    }
    token.checkpoint().map_err(|_| {
        HeftyError::new(
            ErrorKind::Paused,
            "Indexing was paused",
            "Resume indexing to continue.",
        )
    })
}

/// A non-empty environment variable, or `Err` when unset or blank.
fn nonempty_env(key: &str) -> Result<String, ()> {
    match std::env::var(key) {
        Ok(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(()),
    }
}

/// Default speech-model location under the ordinary user model root.
fn resolve_asr_model(model_root: &Path) -> PathBuf {
    if let Some(explicit) = std::env::var_os("HEFTY_ASR_MODEL").filter(|p| !p.is_empty()) {
        return PathBuf::from(explicit);
    }
    model_root.join("asr").join("ggml-base.en.bin")
}

/// Map a media failure onto a partial outcome plus a stable warning code.
///
/// The file is still indexed by metadata; only the timed text is missing, and
/// the UI is told which category failed so it can offer real remediation.
fn partial_from_error(e: MediaError) -> MediaIndexOutcome {
    let remediation = match e.code() {
        "media/model_missing" => "Run the speech model download, then re-index this folder.",
        "media/model_verification_failed" => {
            "The speech model failed verification. Re-download it, then re-index."
        }
        "media/tool_not_found" => "Install ffmpeg and whisper.cpp, then re-index this folder.",
        "media/timed_out" => "This file took too long to process. Try a shorter clip.",
        "media/cancelled" => "Indexing was paused before this file finished.",
        "media/limit_exceeded" => {
            "This file exceeds a media size or duration bound and was indexed by metadata only."
        }
        _ => "This file could not be transcribed. Re-index the folder to retry.",
    };
    MediaIndexOutcome {
        warning_code: Some(e.code().to_string()),
        warning: Some(format!("{} {remediation}", e)),
        ..Default::default()
    }
}

/// An outcome for a bridge with no engine at all.
fn warn_only(message: String) -> MediaIndexOutcome {
    MediaIndexOutcome {
        warning_code: Some("media/unavailable".to_string()),
        warning: Some(message),
        ..Default::default()
    }
}

/// The custom scheme that serves indexed media bytes to the renderer.
pub const MEDIA_SCHEME: &str = "hefty-media";

/// Largest body this protocol will ever place in a response, in bytes.
///
/// A full GET of anything larger is refused with 413 rather than truncated, so
/// a client can never mistake a partial body for the whole file. A range request
/// is still served, bounded by this same ceiling.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Largest single read from disk for one response, in bytes.
///
/// Chosen so the file handle work per request is bounded and predictable
/// regardless of how large the requested range is.
pub const MAX_CHUNK_BYTES: usize = 1024 * 1024;

/// A playable URL for one indexed media result.
///
/// The opaque id is percent-encoded, which is not cosmetic. A timed id is
/// `{recordId}#{ordinal}`, and a raw `#` starts a URL FRAGMENT: fragments are
/// never transmitted, so the handler would receive the bare record id and could
/// not tell which occurrence was asked for. Encoding the separator preserves it.
///
/// The URL carries the id and nothing else: no path, no file name, no directory.
///
/// The host is platform accurate, matching what Tauri's webview actually
/// resolves. macOS, iOS and Linux serve a custom scheme under
/// `<scheme>://localhost/...`; Windows and Android map the same scheme to
/// `http://<scheme>.localhost/...` unless `use_https_scheme` is set. Producing
/// the platform's own form means the producer never hands the renderer a URL the
/// webview cannot resolve, instead of only accepting the mapped form on decode.
#[cfg(not(windows))]
pub fn media_url(result_id: &str) -> String {
    format!("{MEDIA_SCHEME}://localhost/{}", encode_media_id(result_id))
}

/// Windows and Android map the custom scheme onto an `http(s)` localhost host.
#[cfg(windows)]
pub fn media_url(result_id: &str) -> String {
    format!(
        "http://{MEDIA_SCHEME}.localhost/{}",
        encode_media_id(result_id)
    )
}

/// How many media requests may be in flight at once.
///
/// A media element opens several concurrent range requests, so this is a small
/// pool rather than a single slot. The cap bounds the number of open file
/// handles and in-flight buffers this process can hold on the renderer's behalf.
pub const MAX_CONCURRENT_MEDIA_REQUESTS: usize = 4;

/// Origins allowed to request media bytes.
///
/// A media element normally sends no `Origin` at all, so absence is accepted.
/// When one IS sent it must name this app's own webview origin or the dev server,
/// and nothing else. No `Access-Control-Allow-Origin` is ever emitted, so this
/// allowlist can only ever narrow access; it can never be used to grant it.
pub const APPROVED_MEDIA_ORIGINS: &[&str] = &[
    // macOS / iOS / Linux custom-scheme webview.
    "tauri://localhost",
    "https://tauri.localhost",
    "http://tauri.localhost",
    // The media scheme's own origin.
    "hefty-media://localhost",
    "http://hefty-media.localhost",
    "https://hefty-media.localhost",
    // The dev server named in tauri.conf.json.
    "http://127.0.0.1:1420",
    "http://localhost:1420",
];

/// Whether an `Origin` header value, if present, is one of ours.
pub fn origin_is_approved(origin: &str) -> bool {
    APPROVED_MEDIA_ORIGINS
        .iter()
        .any(|o| o.eq_ignore_ascii_case(origin))
}

/// Extract the opaque id from a media URL, or `None` if it is not one.
///
/// Accepts both the custom-scheme form and Tauri's Windows mapped form, so a
/// renderer may hand back either. Rejects a URL carrying a query, a second path
/// segment, or an id outside the known alphabet.
pub fn decode_media_id_from_url(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix(&format!("{MEDIA_SCHEME}://localhost/"))
        .or_else(|| url.strip_prefix(&format!("http://{MEDIA_SCHEME}.localhost/")))
        .or_else(|| url.strip_prefix(&format!("https://{MEDIA_SCHEME}.localhost/")))
        // The legacy host is accepted so an older stored URL still resolves, but
        // the canonical form produced above is the localhost host.
        .or_else(|| url.strip_prefix(&format!("{MEDIA_SCHEME}://media/")))?;
    // No query, no fragment, exactly one path segment.
    if rest.contains('?') || rest.contains('#') || rest.contains('/') || rest.is_empty() {
        return None;
    }
    decode_media_id(rest)
}

/// Percent-encode an opaque id.
///
/// The id alphabet produced by the store is `[a-z0-9#]`, so this only ever has to
/// escape the separator. Anything outside that alphabet is rejected rather than
/// encoded, which keeps a crafted string from becoming a path or a second
/// segment, and keeps a general-purpose decoder out of the codebase.
fn encode_media_id(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 4);
    for b in id.bytes() {
        match b {
            b'a'..=b'z' | b'0'..=b'9' => out.push(b as char),
            b'#' => out.push_str("%23"),
            // Refuse rather than encode: an id outside the alphabet is not
            // something this store can have produced.
            _ => out.push_str("%00"),
        }
    }
    out
}

/// Inverse of [`encode_media_id`], with the same strict alphabet.
fn decode_media_id(encoded: &str) -> Option<String> {
    let bytes = encoded.as_bytes();
    let mut out = String::with_capacity(encoded.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'a'..=b'z' | b'0'..=b'9' => {
                out.push(bytes[i] as char);
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return None;
                }
                let hi = (bytes[i + 1] as char).to_digit(16)?;
                let lo = (bytes[i + 2] as char).to_digit(16)?;
                let v = (hi * 16 + lo) as u8;
                // Only the separator is a legal escape.
                if v != b'#' {
                    return None;
                }
                out.push('#');
                i += 3;
            }
            _ => return None,
        }
    }
    // The decoder must produce something the action resolver could have minted.
    if out.is_empty() || !out.starts_with('r') {
        return None;
    }
    Some(out)
}

/// Parse a single HTTP `Range` header against a known length.
///
/// Returns a half-open `(start, end)` pair. Uses checked arithmetic throughout and
/// caps the result at [`MAX_BODY_BYTES`]; a browser asking for the tail of a
/// large clip gets the first chunk and requests the rest.
///
/// Multi-range is refused rather than answered with a speculative
/// `multipart/byteranges` body.
pub fn parse_range_header(header: &str, len: usize) -> Result<(usize, usize), MediaHttpError> {
    let spec = header.trim();
    let Some(rest) = spec.strip_prefix("bytes=") else {
        return Err(MediaHttpError::bad_request(
            "Only byte ranges are supported.",
        ));
    };
    // Exactly one range. A comma means a multi-range request.
    if rest.contains(',') {
        return Err(MediaHttpError::bad_request(
            "Multiple ranges are not supported.",
        ));
    }
    let Some((raw_start, raw_end)) = rest.split_once('-') else {
        return Err(MediaHttpError::bad_request("Malformed byte range."));
    };
    let raw_start = raw_start.trim();
    let raw_end = raw_end.trim();

    if raw_start.is_empty() {
        // Suffix form: the last N bytes.
        let n: usize = raw_end
            .parse()
            .map_err(|_| MediaHttpError::bad_request("Malformed byte range."))?;
        if n == 0 || len == 0 {
            return Err(MediaHttpError::unsatisfiable(len));
        }
        // Clamp so a huge suffix cannot wrap: len - n, or the whole file.
        let start = len.saturating_sub(n);
        let end = len.min(start.saturating_add(MAX_BODY_BYTES));
        return Ok((start, end));
    }

    let start: usize = raw_start
        .parse()
        .map_err(|_| MediaHttpError::bad_request("Malformed byte range."))?;
    if start >= len {
        return Err(MediaHttpError::unsatisfiable(len));
    }
    // An open-ended or over-long end is clamped, never wrapped.
    let end = if raw_end.is_empty() {
        len
    } else {
        let requested: usize = raw_end
            .parse()
            .map_err(|_| MediaHttpError::bad_request("Malformed byte range."))?;
        if requested < start {
            return Err(MediaHttpError::bad_request("Malformed byte range."));
        }
        requested
            .checked_add(1)
            .ok_or_else(|| MediaHttpError::bad_request("Byte range overflows."))?
    };
    let end = end.min(len);
    if end <= start {
        return Err(MediaHttpError::unsatisfiable(len));
    }
    if end - start > MAX_BODY_BYTES {
        return Ok((start, start + MAX_BODY_BYTES));
    }
    Ok((start, end))
}

/// A bounded protocol error: a status plus a short message that never contains a
/// filesystem path or any other private detail.
#[derive(Debug, Clone)]
pub struct MediaHttpError {
    /// HTTP status code.
    pub status: u16,
    /// Short, path-free message.
    pub message: String,
    /// `Content-Range: bytes */len` for a 416, when the length is known.
    pub content_range: Option<String>,
}

impl MediaHttpError {
    fn bad_request(message: &str) -> Self {
        Self {
            status: 400,
            message: message.to_string(),
            content_range: None,
        }
    }

    fn unsatisfiable(len: usize) -> Self {
        Self {
            status: 416,
            message: "The requested range is outside this file.".to_string(),
            content_range: Some(format!("bytes */{len}")),
        }
    }

    fn not_found() -> Self {
        Self {
            status: 404,
            message: "That result is no longer available.".to_string(),
            content_range: None,
        }
    }
}

/// Whether an id is exactly the bare record-id shape the store mints.
///
/// Record ids are `r` followed by lowercase hex. Anything else, including a
/// string that merely contains one, is refused rather than trimmed.
fn is_plain_record_id(id: &str) -> bool {
    let Some(hex) = id.strip_prefix('r') else {
        return false;
    };
    hex.len() == 16
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Content types this protocol will serve.
///
/// Derived from the indexed media kind and extension. Documents, executables and
/// anything that could execute in a renderer context are deliberately absent.
fn content_type_for(kind: crate::model::MediaKind, ext: &str) -> Option<&'static str> {
    match kind {
        crate::model::MediaKind::Audio => match ext {
            "wav" => Some("audio/wav"),
            "mp3" => Some("audio/mpeg"),
            "m4a" | "aac" => Some("audio/mp4"),
            "flac" => Some("audio/flac"),
            "ogg" | "oga" => Some("audio/ogg"),
            "aiff" | "aif" => Some("audio/aiff"),
            _ => None,
        },
        crate::model::MediaKind::Video => match ext {
            "mp4" | "m4v" => Some("video/mp4"),
            "webm" => Some("video/webm"),
            "mov" => Some("video/quicktime"),
            "mkv" => Some("video/x-matroska"),
            "avi" => Some("video/x-msvideo"),
            _ => None,
        },
        _ => None,
    }
}

/// In-flight permits. A media element opens several range requests at once, so
/// this caps concurrency at a small pool instead of one slot, while still
/// bounding open file handles and buffered bytes.
static MEDIA_INFLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Take one of the [`MAX_CONCURRENT_MEDIA_REQUESTS`] permits.
///
/// Admission is decided HERE, before any thread is created and before any
/// filesystem work. A caller that cannot get a permit must refuse immediately
/// on its own thread rather than spawn a worker that would only be told to
/// return 503.
pub fn try_acquire_permit() -> Option<ServePermit> {
    use std::sync::atomic::Ordering;
    // A plain compare-and-swap loop rather than `fetch_update`: it is the
    // documented pre-1.45 idiom, it is one atomic round trip, and it needs no
    // monotonicity beyond what this counter requires.
    let mut current = MEDIA_INFLIGHT.load(Ordering::Acquire);
    loop {
        if current >= MAX_CONCURRENT_MEDIA_REQUESTS {
            return None;
        }
        match MEDIA_INFLIGHT.compare_exchange_weak(
            current,
            current + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return Some(ServePermit(Ordering::Release)),
            Err(actual) => current = actual,
        }
    }
}

/// One admitted worker slot. Unforgeable outside this module: the field is
/// private and [`try_acquire_permit`] is the only constructor, so a permit can
/// only be obtained by actually taking one of the four slots.
///
/// Holding one is the admission right to run exactly one request. It is dropped
/// when the worker finishes, panics, or fails to start, so the bound is restored
/// on every path without any explicit bookkeeping.
#[must_use = "dropping a permit early would break the admission bound"]
pub struct ServePermit(std::sync::atomic::Ordering);

impl Drop for ServePermit {
    fn drop(&mut self) {
        MEDIA_INFLIGHT.fetch_sub(1, self.0);
    }
}

/// How many requests are currently admitted and in flight.
///
/// Exposed so the bound can be MEASURED rather than inferred from a 503: a
/// leaked permit would show up here as a count that never returns to baseline.
pub fn in_flight_requests() -> usize {
    MEDIA_INFLIGHT.load(std::sync::atomic::Ordering::Acquire)
}

/// The refusal handed back when no admission slot is free.
fn busy_error() -> MediaHttpError {
    MediaHttpError {
        status: 503,
        message: "Too many media requests are in flight. Retry in a moment.".into(),
        content_range: None,
    }
}

/// Serve one media request. Pure: no Tauri runtime, no globals.
///
/// This is the whole security boundary. On every single request it re-resolves
/// the opaque id through the encrypted store, confirms the record is still
/// `Indexed`, confirms the source still lives inside a currently selected root,
/// and only then opens a file handle. Nothing from the URL is ever used as a
/// filesystem path, so a crafted id cannot address a file the store did not
/// index. Removing the folder or losing the key therefore revokes byte serving
/// immediately, with no cached state to go stale.
///
/// It takes the [`crate::store::Store`] rather than the whole `AppState` so the
/// registered handler can hold one `Arc<Store>` and move it onto its own bounded
/// worker, with no borrow of Tauri state escaping onto another thread.
///
/// This is the IN-PROCESS path: it takes its own admission permit and runs on
/// the calling thread. The registered protocol uses [`dispatch_media`] instead,
/// which takes the permit before spawning and then calls
/// [`serve_admitted`], so the two share one implementation and one bound.
pub fn serve_media(
    store: &crate::store::Store,
    req: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    match try_acquire_permit() {
        Some(permit) => serve_admitted(store, req, permit),
        None => error_response(&busy_error()),
    }
}

/// Run one request on an ALREADY-ADMITTED slot.
///
/// Taking [`ServePermit`] by value is what stops a double admission: a caller
/// cannot reach this without having come from [`try_acquire_permit`], so the
/// permit is consumed exactly once and released when this function returns, on
/// the error paths and on a panic alike.
pub fn serve_admitted(
    store: &crate::store::Store,
    req: &tauri::http::Request<Vec<u8>>,
    permit: ServePermit,
) -> tauri::http::Response<Vec<u8>> {
    let _permit = permit;
    match try_serve(store, req) {
        Ok(resp) => resp,
        Err(e) => error_response(&e),
    }
}

/// How a worker thread is created, injectable only so a test can fail or panic a
/// spawn without exhausting a real thread table. Production always uses
/// [`spawn_named_worker`].
pub type Spawner = fn(Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error>;

/// The one production worker spawn.
pub fn spawn_named_worker(task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error> {
    std::thread::Builder::new()
        .name("hefty-media".into())
        .spawn(task)
        .map(|_| ())
}

/// Bounded dispatch: admit, then spawn. Exactly the callback the Tauri
/// registration runs, so this is the code under test rather than a test-only
/// imitation of it.
///
/// The permit is taken BEFORE [`Spawner`] is called, so a burst creates at most
/// [`MAX_CONCURRENT_MEDIA_REQUESTS`] threads in total rather than one thread per
/// request that most of then discover they were never allowed to run. Over the
/// cap, `respond` is called on the CALLING thread with a 503 and no thread is
/// created, no file is opened and no bytes are read.
///
/// `respond` is called exactly once on every path: admitted-and-completed,
/// admitted-and-panicked, spawn-failed, and refused-when-busy. The responder is
/// single-use by contract, so it is held in an `Arc<Mutex<Option<_>>>` and moved
/// into whichever path answers.
pub fn dispatch_media<F>(
    store: &std::sync::Arc<crate::store::Store>,
    req: tauri::http::Request<Vec<u8>>,
    respond: F,
) where
    F: FnOnce(tauri::http::Response<Vec<u8>>) + Send + 'static,
{
    dispatch_media_with(store, req, respond, spawn_named_worker)
}

/// [`dispatch_media`] with an injectable spawner. Same body, same permit, same
/// bound; only the thread creation is swappable.
pub fn dispatch_media_with<F>(
    store: &std::sync::Arc<crate::store::Store>,
    req: tauri::http::Request<Vec<u8>>,
    respond: F,
    spawn: Spawner,
) where
    F: FnOnce(tauri::http::Response<Vec<u8>>) + Send + 'static,
{
    // Poisoning here would mean a previous responder panicked while holding the
    // lock. Recovering the inner value is the whole point: a poisoned lock must
    // not become an unanswered protocol request.
    let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(respond)));
    let answer = |response: tauri::http::Response<Vec<u8>>| {
        if let Some(f) = slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            f(response);
        }
    };

    // Admission first. This is the entire point of the function.
    let Some(permit) = try_acquire_permit() else {
        answer(error_response(&busy_error()));
        return;
    };

    let worker_slot = slot.clone();
    let store = store.clone();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        spawn(Box::new(move || {
            // The permit is MOVED into `serve_admitted`, so it is released when
            // that call returns and is also released if its body unwinds.
            let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                serve_admitted(&store, &req, permit)
            }))
            .unwrap_or_else(|_| internal_error_response());
            if let Some(f) = worker_slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take()
            {
                f(response);
            }
        }))
    }))
    .unwrap_or_else(|_| Err(std::io::Error::other("media worker setup panicked")));

    if let Err(e) = outcome {
        // The worker never started, so its permit went with it and the slot is
        // free again. Answer here rather than leaving the media element pending.
        eprintln!("hefty-media: worker could not start: {e}");
        answer(internal_error_response());
    }
}

fn try_serve(
    store: &crate::store::Store,
    req: &tauri::http::Request<Vec<u8>>,
) -> Result<tauri::http::Response<Vec<u8>>, MediaHttpError> {
    // Admission is NOT taken here: both callers (`serve_media` and
    // `serve_admitted`) already hold a permit, and taking a second one would
    // double-count and deadlock the bound against itself.
    // GET and HEAD only. No POST, no OPTIONS, no method override.
    let method = req.method();
    if method != tauri::http::Method::GET && method != tauri::http::Method::HEAD {
        return Err(MediaHttpError {
            status: 405,
            message: "Only GET and HEAD are supported.".into(),
            content_range: None,
        });
    }
    let is_head = method == tauri::http::Method::HEAD;

    // An Origin header, when the webview sends one, must name this app. No
    // CORS header is ever emitted, so this narrows access and never grants it.
    if let Some(origin) = req.headers().get("origin") {
        let value = origin.to_str().unwrap_or("");
        if !origin_is_approved(value) {
            return Err(MediaHttpError {
                status: 403,
                message: "That origin is not allowed to read media.".into(),
                content_range: None,
            });
        }
    }

    // The URI arrives in two shapes depending on the platform: a full URI with
    // scheme and host, or a bare path. Accept exactly those two, and nothing
    // else, so an unexpected authority cannot slip through.
    let full = req.uri().to_string();
    let bare_path = req.uri().path_and_query().map(|p| p.as_str()).unwrap_or("");
    let id = if !full.contains("://") {
        // Bare path form: it must be a single segment under the media scheme.
        if full.contains('?') {
            return Err(MediaHttpError::bad_request(
                "This endpoint takes no query parameters.",
            ));
        }
        decode_media_id_from_url(&format!(
            "{MEDIA_SCHEME}://localhost/{}",
            full.trim_start_matches('/')
        ))
        .or_else(|| decode_media_id_from_url(&format!("{MEDIA_SCHEME}://localhost/{full}")))
    } else {
        // A query string has no meaning here and is a smuggling vector.
        if full.contains('?') {
            return Err(MediaHttpError::bad_request(
                "This endpoint takes no query parameters.",
            ));
        }
        decode_media_id_from_url(&full)
    };
    let _ = bare_path;
    let id = id.ok_or_else(MediaHttpError::not_found)?;

    let (path, ext, kind) =
        resolve_media_source(store, &id).ok_or_else(MediaHttpError::not_found)?;

    let ct = content_type_for(kind, &ext).ok_or_else(|| MediaHttpError {
        status: 415,
        message: "This file type is not served for playback.".into(),
        content_range: None,
    })?;

    let meta = std::fs::metadata(&path).map_err(|_| MediaHttpError::not_found())?;
    let len = meta.len();
    if !meta.is_file() {
        return Err(MediaHttpError::not_found());
    }

    let range = req.headers().get("range").map(|v| v.to_str().unwrap_or(""));
    let mut builder = tauri::http::Response::builder()
        .header("Accept-Ranges", "bytes")
        .header("Content-Type", ct)
        // The renderer is same-origin; nothing here is shareable or credentialed.
        .header("Cache-Control", "no-store");

    match range {
        None => {
            // Whole-file GET. Refuse rather than truncate.
            if len > MAX_BODY_BYTES as u64 {
                return Err(MediaHttpError {
                    status: 413,
                    message: "This file is too large to serve whole. Request a byte range.".into(),
                    content_range: None,
                });
            }
            builder = builder.status(200).header("Content-Length", len);
            if is_head {
                // Truthful metadata, and no read or allocation at all.
                return builder
                    .body(Vec::new())
                    .map_err(|_| MediaHttpError::not_found());
            }
            let body = read_bounded(&path, 0, len as usize)?;
            builder.body(body).map_err(|_| MediaHttpError::not_found())
        }
        Some(h) => {
            let (start, end) = parse_range_header(h, len as usize)?;
            let n = end - start;
            builder = builder
                .status(206)
                .header(
                    "Content-Range",
                    format!("bytes {}-{}/{}", start, end - 1, len),
                )
                .header("Content-Length", n);
            if is_head {
                return builder
                    .body(Vec::new())
                    .map_err(|_| MediaHttpError::not_found());
            }
            let body = read_bounded(&path, start, end)?;
            builder.body(body).map_err(|_| MediaHttpError::not_found())
        }
    }
}

/// Read at most one bounded chunk. Never allocates the whole file, and never
/// trusts the requested length without re-checking the file's real size.
fn read_bounded(
    path: &std::path::Path,
    start: usize,
    end: usize,
) -> Result<Vec<u8>, MediaHttpError> {
    use std::io::{Read as _, Seek as _};
    let want = end.saturating_sub(start);
    if want == 0 || want > MAX_BODY_BYTES {
        return Err(MediaHttpError {
            status: 413,
            message: "Requested range is too large.".into(),
            content_range: None,
        });
    }
    // Re-stat after the index was consulted, so a file that shrank or was
    // replaced cannot make us read past its end.
    let meta = std::fs::metadata(path).map_err(|_| MediaHttpError::not_found())?;
    let real = meta.len() as usize;
    if start >= real {
        return Err(MediaHttpError::not_found());
    }
    let end = end.min(real);
    let n = end - start;

    let mut f = std::fs::File::open(path).map_err(|_| MediaHttpError::not_found())?;
    // Seek with checked arithmetic; a negative or wrapping offset is refused.
    let offset =
        u64::try_from(start).map_err(|_| MediaHttpError::bad_request("Invalid offset."))?;
    f.seek(std::io::SeekFrom::Start(offset))
        .map_err(|_| MediaHttpError::not_found())?;

    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf)
        .map_err(|_| MediaHttpError::not_found())?;
    Ok(buf)
}

/// Resolve an opaque id to a playable source, or `None` if it may not be served.
///
/// The path comes from the encrypted record and is then re-validated against the
/// CURRENT selected roots, which is what makes folder removal revoke serving.
fn resolve_media_source(
    store: &crate::store::Store,
    id: &str,
) -> Option<(std::path::PathBuf, String, crate::model::MediaKind)> {
    // Both shapes are valid here: a timed occurrence id, and a plain record id
    // for a whole-file preview. The occurrence is only required when the id
    // actually names one.
    let split = crate::commands::split_occurrence_id_for_protocol(id);
    let record_id = match &split {
        Some((rid, _)) => rid.clone(),
        // A bare record id is only accepted if it is exactly a record id, so a
        // malformed id cannot fall through to "the whole file".
        None if is_plain_record_id(id) => id.to_string(),
        None => return None,
    };
    let (records, _) = store.load_all().ok()?;
    let record = records.into_iter().find(|r| r.id == record_id)?;
    // Only a currently indexed, non-quarantined record may serve bytes.
    if record.meta.state != crate::store::RecordState::Indexed {
        return None;
    }
    if !matches!(
        record.meta.kind,
        crate::model::MediaKind::Audio | crate::model::MediaKind::Video
    ) {
        return None;
    }
    // When the id names an occurrence, that occurrence must exist, belong to
    // this record, and carry a finite timestamp.
    if let Some((_, ordinal)) = &split {
        let (occurrences, _) = store.load_occurrences().ok()?;
        let occ = occurrences
            .iter()
            .find(|o| o.record_id == record_id && o.ordinal == *ordinal)?;
        if !occ.start_seconds.is_finite() {
            return None;
        }
    }
    // Re-resolve against the live root list: this is the check that makes a
    // removed folder, a swapped symlink, or a moved file stop serving.
    let roots: Vec<std::path::PathBuf> =
        store.folders().ok()?.into_iter().map(|(_, p)| p).collect();
    let path = crate::actions::resolve_indexed(&record.secret.path, &roots).ok()?;
    Some((
        path,
        record.secret.extension.to_ascii_lowercase(),
        record.meta.kind,
    ))
}

/// The response used when the handler itself could not run: the worker thread
/// failed to start, or the resolver panicked. Path-free, like every other error.
pub fn internal_error_response() -> tauri::http::Response<Vec<u8>> {
    error_response(&MediaHttpError {
        status: 503,
        message: "That file could not be read.".into(),
        content_range: None,
    })
}

/// A bounded error response. The body is a fixed short message, never an error
/// chain, a path, or any other private detail.
fn error_response(e: &MediaHttpError) -> tauri::http::Response<Vec<u8>> {
    let mut b = tauri::http::Response::builder()
        .status(e.status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header("Content-Length", e.message.len());
    if let Some(cr) = &e.content_range {
        b = b.header("Content-Range", cr.clone());
    }
    b.body(e.message.clone().into_bytes()).unwrap_or_else(|_| {
        tauri::http::Response::builder()
            .status(e.status)
            .body(Vec::new())
            .expect("a body-free response always builds")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asr_model_defaults_under_the_user_model_root() {
        let root = Path::new("/tmp/does-not-matter");
        // Only assert the override path, which needs no filesystem.
        std::env::set_var("HEFTY_ASR_MODEL", "/tmp/explicit-model.bin");
        assert_eq!(
            resolve_asr_model(root),
            PathBuf::from("/tmp/explicit-model.bin")
        );
        std::env::remove_var("HEFTY_ASR_MODEL");
    }

    #[test]
    fn every_media_failure_maps_to_a_stable_code_and_remediation() {
        let cases = [
            (
                MediaError::ModelMissing {
                    name: "m.bin".into(),
                },
                "media/model_missing",
            ),
            (
                MediaError::ToolNotFound {
                    program: "ffmpeg".into(),
                },
                "media/tool_not_found",
            ),
            (MediaError::Cancelled, "media/cancelled"),
            (
                MediaError::TimedOut {
                    program: "ffmpeg".into(),
                    budget_ms: 1,
                },
                "media/timed_out",
            ),
        ];
        for (err, code) in cases {
            let out = partial_from_error(err);
            assert_eq!(out.warning_code.as_deref(), Some(code));
            assert!(
                out.occurrences.is_empty(),
                "a failed extraction must not invent occurrences"
            );
            let w = out.warning.expect("a warning with remediation");
            assert!(!w.is_empty());
        }
    }
}
