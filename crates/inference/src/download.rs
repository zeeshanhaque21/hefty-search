use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::error::{ErrorCode, InferenceError};
use crate::hash::sha256_file;
use crate::manifest::{Manifest, ManifestFile, ModelSpec};
use crate::types::ModelProgress;
use crate::url_policy::UrlPolicy;
use crate::{human_bytes, l2_normalize};

/// Roots with a `prepare_models` run currently in flight in this process.
///
/// `prepare_models` is a free function, so this registry is how an `InferenceEngine` over the same
/// root learns that a download is running without sharing state through the engine.
static ACTIVE_ROOTS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

/// True when a `prepare_models` run for `root` is in flight in this process.
#[must_use]
pub(crate) fn is_downloading(root: &Path) -> bool {
    ACTIVE_ROOTS
        .lock()
        .map(|roots| roots.contains(root))
        .unwrap_or(false)
}

/// Guard that removes the root from [`ACTIVE_ROOTS`] on drop, including on panic.
struct ActiveGuard(PathBuf);

impl ActiveGuard {
    fn enter(root: &Path) -> Result<Self, InferenceError> {
        let mut roots = ACTIVE_ROOTS.lock().map_err(|_| {
            InferenceError::new(
                ErrorCode::Runtime,
                "model download registry was poisoned by an earlier panic",
            )
        })?;
        roots.insert(root.to_path_buf());
        Ok(Self(root.to_path_buf()))
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        if let Ok(mut roots) = ACTIVE_ROOTS.lock() {
            roots.remove(&self.0);
        }
    }
}

/// Bounded per-request timeout. A stalled connection fails with an actionable error instead of hanging.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// Progress is reported at most this often, per file, to keep the callback cheap.
const PROGRESS_INTERVAL_BYTES: u64 = 8 << 20;

/// Downloads every pinned file, verifying digests before renaming into place.
///
/// # Errors
/// Returns [`ErrorCode::DownloadFailed`], [`ErrorCode::ChecksumMismatch`], or [`ErrorCode::Io`].
pub fn prepare_models(
    model_root: &Path,
    manifest: &Manifest,
    mut progress: impl FnMut(ModelProgress),
) -> Result<(), InferenceError> {
    let _active = ActiveGuard::enter(model_root)?;
    fs::create_dir_all(model_root).map_err(|e| {
        InferenceError::new(
            ErrorCode::Io,
            format!("cannot create model root {}: {e}", model_root.display()),
        )
    })?;

    let total = manifest.total_bytes();
    let mut verified: u64 = 0;
    let specs = [&manifest.visual, &manifest.text];
    for spec in specs {
        let dir = model_root.join(&spec.directory);
        fs::create_dir_all(&dir).map_err(|e| {
            InferenceError::new(
                ErrorCode::Io,
                format!("cannot create model directory {}: {e}", dir.display()),
            )
        })?;
        for file in &spec.files {
            let target = dir.join(&file.path);
            if cached_file_is_valid(&target, file) {
                verified += file.bytes;
                progress(ModelProgress {
                    downloaded_bytes: verified,
                    total_bytes: total,
                    message: format!("{} already verified", file.path),
                });
                continue;
            }
            // A cached file that exists but fails verification is never trusted; it is replaced.
            let _ = fs::remove_file(&target);
            download_one(file, &target, &spec.id, verified, total, &mut progress)?;
            verified += file.bytes;
            progress(ModelProgress {
                downloaded_bytes: verified,
                total_bytes: total,
                message: format!("{} verified", file.path),
            });
        }
    }
    progress(ModelProgress {
        downloaded_bytes: total,
        total_bytes: total,
        message: format!(
            "all pinned model files present and verified ({})",
            human_bytes(total)
        ),
    });
    Ok(())
}

/// True when the file is present with the pinned size and digest.
fn cached_file_is_valid(path: &Path, file: &crate::manifest::ManifestFile) -> bool {
    if !path.is_file() {
        return false;
    }
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() == file.bytes => sha256_file(path)
            .map(|digest| digest == file.sha256)
            .unwrap_or(false),
        _ => false,
    }
}

/// Streams one file to `<target>.part`, resumes a partial download, verifies, then renames.
///
/// # Errors
/// Returns a typed error on network failure, short read, or digest mismatch.
fn download_one(
    file: &crate::manifest::ManifestFile,
    target: &Path,
    model_id: &str,
    already: u64,
    total: u64,
    progress: &mut impl FnMut(ModelProgress),
) -> Result<(), InferenceError> {
    let part = partial_path(target);
    if let Some(parent) = part.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let resume_from = existing_bytes(&part);
    if resume_from > 0 && resume_from >= file.bytes {
        // A stale or over-long partial is not resumable. Start clean.
        let _ = fs::remove_file(&part);
    }
    let offset = if resume_from > 0 && resume_from < file.bytes {
        resume_from
    } else {
        0
    };

    // The initial URL is checked here, before the client exists, so a bad pin never opens a socket.
    let policy = UrlPolicy::default();
    policy.check(&file.url)?;

    let refusal: RefusalSlot = Arc::new(Mutex::new(None));
    let client = build_client(&policy, model_id, &refusal)?;

    let mut request = client.get(&file.url);
    if offset > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    // Errors report the host and reason only. `file.url` is never echoed: a redirect target carries
    // a signed query string, and a message must not become a secret store.
    let mut response = request
        .send()
        .map_err(|e| send_error(&refusal, model_id, file, e))?;
    if !response.status().is_success() {
        return Err(InferenceError::new(
            ErrorCode::DownloadFailed,
            format!(
                "downloading {} for {model_id} returned HTTP {}. Check network access to the approved model distribution hosts.",
                file.path,
                response.status().as_u16()
            ),
        ));
    }
    // A server that ignores Range answers 200 with the whole body; restart so the digest is computed over one contiguous stream.
    if offset > 0 && response.status() == reqwest::StatusCode::OK {
        let _ = fs::remove_file(&part);
        return download_one(file, target, model_id, already, total, progress);
    }

    let mut sink = open_for_append(&part, offset)?;
    let mut hasher = if offset > 0 {
        hash_existing_prefix(&part, offset)?
    } else {
        Sha256::new()
    };
    let mut buffer = vec![0u8; 1 << 20];
    let mut written = offset;
    let mut since_report = 0u64;

    progress(ModelProgress {
        downloaded_bytes: already + written,
        total_bytes: total,
        message: format!(
            "downloading {} ({}/{})",
            file.path,
            human_bytes(written),
            human_bytes(file.bytes)
        ),
    });

    loop {
        let read = response.read(&mut buffer).map_err(|e| {
            InferenceError::new(
                ErrorCode::DownloadFailed,
                format!(
                    "transfer of {} for {model_id} failed after {}: {e}",
                    file.path,
                    human_bytes(written)
                ),
            )
        })?;
        if read == 0 {
            break;
        }
        sink.write_all(&buffer[..read]).map_err(|e| {
            InferenceError::new(
                ErrorCode::Io,
                format!("cannot write {}: {e}", part.display()),
            )
        })?;
        hasher.update(&buffer[..read]);
        written += read as u64;
        since_report += read as u64;
        if since_report >= PROGRESS_INTERVAL_BYTES {
            since_report = 0;
            sink.flush().ok();
            progress(ModelProgress {
                downloaded_bytes: already + written.min(file.bytes),
                total_bytes: total,
                message: format!(
                    "downloading {} ({}/{})",
                    file.path,
                    human_bytes(written.min(file.bytes)),
                    human_bytes(file.bytes)
                ),
            });
        }
    }
    sink.flush().map_err(|e| {
        InferenceError::new(
            ErrorCode::Io,
            format!("cannot flush {}: {e}", part.display()),
        )
    })?;
    drop(sink);

    if written != file.bytes {
        return Err(InferenceError::new(
            ErrorCode::DownloadFailed,
            format!(
                "download of {} for {model_id} ended early at {} of {}. Re-run prepare_models to resume.",
                file.path,
                human_bytes(written),
                human_bytes(file.bytes)
            ),
        ));
    }

    let digest = hex(&hasher.finalize());
    if digest != file.sha256 {
        // Keep the part file out of the final name so a corrupt download is never accepted as complete.
        let _ = fs::remove_file(&part);
        return Err(InferenceError::new(
            ErrorCode::ChecksumMismatch,
            format!(
                "downloaded {} for {model_id} failed checksum verification: expected sha256 {}, found {}. The partial file was discarded.",
                file.path, file.sha256, digest
            ),
        ));
    }

    fs::rename(&part, target).map_err(|e| {
        InferenceError::new(
            ErrorCode::Io,
            format!(
                "cannot move verified download {} into place at {}: {e}",
                part.display(),
                target.display()
            ),
        )
    })?;
    Ok(())
}

/// Shared slot holding the typed policy refusal, if one happened during a redirect chain.
///
/// `reqwest` collapses a redirect-policy error into a generic builder error, so the refusal is
/// stashed here and preferred when reporting, keeping the message actionable rather than opaque.
type RefusalSlot = Arc<Mutex<Option<InferenceError>>>;

/// Builds an HTTP client that re-checks policy on the initial URL and on every redirect hop.
///
/// `reqwest`'s default redirect following is replaced with a custom policy so an unapproved
/// destination is refused *before* the request to it is issued, rather than being fetched and only
/// later rejected by checksum. Trusting the default would still protect integrity, but it would let
/// a redirected request reach a host the contract does not allow.
fn build_client(
    policy: &UrlPolicy,
    model_id: &str,
    refusal: &RefusalSlot,
) -> Result<reqwest::blocking::Client, InferenceError> {
    // Arc so the policy and the slot can be moved into the redirect closure.
    let policy = Arc::new(policy.clone());
    let refusal = Arc::clone(refusal);
    reqwest::blocking::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            // `previous()` includes the initial URL, so the number of hops already followed is
            // one less than its length.
            let previous = attempt.previous();
            // `previous()` holds the initial URL plus every hop already followed, so its length is
            // the 1-based index of the hop now being considered.
            let hop = previous.len();
            let from = previous.last().map(ToString::to_string).unwrap_or_default();
            let next = attempt.url().to_string();
            match policy.check_redirect(&from, &next, hop) {
                Ok(_) => attempt.follow(),
                Err(error) => {
                    if let Ok(mut slot) = refusal.lock() {
                        *slot = Some(error);
                    }
                    // `.error` stops the chain and fails the request; no connection to the
                    // disallowed destination is made.
                    attempt.error(
                        "redirect to a destination outside the approved model distribution hosts was refused",
                    )
                }
            }
        }))
        .build()
        .map_err(|e| {
            InferenceError::new(
                ErrorCode::DownloadFailed,
                format!("cannot create HTTP client for {model_id}: {e}"),
            )
        })
}

/// Turns a send failure into a typed error, preferring a recorded policy refusal over reqwest's
/// generic redirect error.
fn send_error(
    refusal: &RefusalSlot,
    model_id: &str,
    file: &ManifestFile,
    error: reqwest::Error,
) -> InferenceError {
    if let Ok(slot) = refusal.lock() {
        if let Some(typed) = slot.as_ref() {
            return InferenceError::new(
                typed.code(),
                format!(
                    "{} while fetching {} for {model_id}",
                    typed.message(),
                    file.path
                ),
            );
        }
    }
    InferenceError::new(
        ErrorCode::DownloadFailed,
        format!("cannot fetch {} for {model_id}: {error}", file.path),
    )
}

fn partial_path(target: &Path) -> PathBuf {
    let mut name = target
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".part");
    target.with_file_name(name)
}

fn existing_bytes(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn open_for_append(path: &Path, offset: u64) -> Result<File, InferenceError> {
    let mut options = OpenOptions::new();
    options.write(true).create(true);
    if offset > 0 {
        options.append(true);
    } else {
        options.truncate(true);
    }
    let mut file = options.open(path).map_err(|e| {
        InferenceError::new(
            ErrorCode::Io,
            format!("cannot open {} for writing: {e}", path.display()),
        )
    })?;
    if offset > 0 {
        file.set_len(offset).map_err(|e| {
            InferenceError::new(
                ErrorCode::Io,
                format!(
                    "cannot truncate {} to resume at {offset}: {e}",
                    path.display()
                ),
            )
        })?;
        // Append mode ignores seek on some platforms; the length is authoritative for the digest prefix.
        let _ = file.seek(SeekFrom::Start(offset));
    }
    Ok(file)
}

/// Hashes the already-present prefix so a resumed download still yields the whole-file digest.
fn hash_existing_prefix(path: &Path, len: u64) -> Result<Sha256, InferenceError> {
    let mut file = File::open(path).map_err(|e| {
        InferenceError::new(
            ErrorCode::Io,
            format!(
                "cannot reopen {} to hash the resumed prefix: {e}",
                path.display()
            ),
        )
    })?;
    let mut hasher = Sha256::new();
    let mut remaining = len;
    let mut buffer = vec![0u8; 1 << 20];
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
        let read = file.read(&mut buffer[..want]).map_err(|e| {
            InferenceError::new(
                ErrorCode::Io,
                format!(
                    "cannot read {} to hash the resumed prefix: {e}",
                    path.display()
                ),
            )
        })?;
        if read == 0 {
            return Err(InferenceError::new(
                ErrorCode::DownloadFailed,
                format!(
                    "partial download {} shrank while resuming; re-run prepare_models to restart it",
                    path.display()
                ),
            ));
        }
        hasher.update(&buffer[..read]);
        remaining -= read as u64;
    }
    Ok(hasher)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(byte & 0x0f), 16).unwrap_or('0'));
    }
    out
}

/// Normalises a vector, rejecting zero and non-finite outputs instead of returning a meaningless embedding.
///
/// # Errors
/// Returns [`ErrorCode::UnexpectedModelOutput`] when the model produced a degenerate vector.
pub(crate) fn normalize_checked(
    mut vector: Vec<f32>,
    what: &str,
) -> Result<Vec<f32>, InferenceError> {
    if vector.iter().any(|v| !v.is_finite()) {
        return Err(InferenceError::new(
            ErrorCode::UnexpectedModelOutput,
            format!("{what} produced non-finite embedding values"),
        ));
    }
    let before = crate::l2_norm(&vector);
    l2_normalize(&mut vector);
    if before <= f32::EPSILON {
        return Err(InferenceError::new(
            ErrorCode::UnexpectedModelOutput,
            format!("{what} produced a zero vector, which cannot be normalised"),
        ));
    }
    Ok(vector)
}

/// Verifies every pinned file of both specs, without loading any session.
///
/// # Errors
/// Returns the first missing or corrupt file as a typed error.
pub(crate) fn verify_all(root: &Path, manifest: &Manifest) -> Result<(), InferenceError> {
    for spec in [&manifest.visual, &manifest.text] {
        verify_spec_files(root, spec)?;
    }
    Ok(())
}

pub(crate) fn verify_spec_files(root: &Path, spec: &ModelSpec) -> Result<(), InferenceError> {
    let dir = root.join(&spec.directory);
    for file in &spec.files {
        let target = dir.join(&file.path);
        crate::hash::verify_file(&dir, file).map_err(|e| match e.code() {
            ErrorCode::ModelsMissing => InferenceError::new(
                e.code(),
                format!(
                    "{} is not downloaded. Run prepare_models to fetch the pinned {} model files ({}).",
                    target.display(),
                    spec.id,
                    human_bytes(spec.files.iter().map(|f| f.bytes).sum())
                ),
            ),
            _ => e,
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModelProgress;

    /// Serves exactly one request with a fixed raw HTTP response, then stops accepting.
    ///
    /// A raw `TcpListener` is enough and avoids adding a server dependency: these tests only need
    /// a socket that answers with a redirect line and a counter that proves it was never reached.
    fn serve_once(response: &'static str) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind fixture listener");
        let port = listener.local_addr().expect("fixture addr").port();
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming().take(1) {
                let Ok(mut stream) = stream else { continue };
                let mut buffer = [0u8; 2048];
                use std::io::ErrorKind;
                // Read until the request head is complete; the fixture never parses the request.
                let mut read = 0;
                while read < buffer.len() {
                    match stream.read(&mut buffer[read..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            read += n;
                            if buffer[..read].windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Write);
                if stream.read(&mut [0u8; 1]).is_ok() {
                    return;
                }
                let _: ErrorKind = ErrorKind::Other;
            }
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    /// Counts connections for `idle_ms` after the first one, so a test can assert that a refused
    /// destination was never contacted even once.
    fn count_connections(idle_ms: u64) -> (u16, Arc<Mutex<usize>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind counter listener");
        let port = listener.local_addr().expect("counter addr").port();
        let counter = Arc::new(Mutex::new(0usize));
        let observed = Arc::clone(&counter);
        std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_millis(idle_ms);
            loop {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    return;
                }
                match listener.set_nonblocking(true) {
                    Ok(()) => {}
                    Err(_) => return,
                }
                match listener.accept() {
                    Ok((stream, _)) => {
                        if let Ok(mut guard) = observed.lock() {
                            *guard += 1;
                        }
                        drop(stream);
                        let _ = listener.set_nonblocking(false);
                        let _ = stream_shutdown(&listener);
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => return,
                }
            }
        });
        (port, counter)
    }

    fn stream_shutdown(listener: &std::net::TcpListener) -> std::io::Result<()> {
        // Round-trips back to blocking mode so the accept loop can use a read timeout.
        listener.set_nonblocking(false)
    }

    /// Control for the counter-based tests below: it must actually observe a connection.
    ///
    /// Without this, "the denied target saw 0 connections" would pass just as well if the counter
    /// were broken, so the zero assertions would prove nothing.
    #[test]
    fn the_deny_target_counter_observes_a_real_connection() {
        let (port, hits) = count_connections(1500);
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("direct connect");
        let _ = stream.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
        std::thread::sleep(Duration::from_millis(1700));
        let seen = hits.lock().map(|c| *c).unwrap_or(0);
        assert!(
            seen >= 1,
            "the counter saw no connection, so it cannot prove a refusal"
        );
    }

    #[test]
    fn redirect_to_an_unapproved_host_is_refused_before_the_target_is_contacted() {
        // The deny target counts connections. Zero means the request never reached it, which is the
        // whole point: an unapproved destination is refused by inspection, not fetched and rejected
        // later by checksum.
        let (deny_port, deny_hits) = count_connections(2500);
        let deny_url = format!("https://127.0.0.1:{deny_port}/payload.bin");
        let redirect = format!("HTTP/1.1 302 Found\r\nLocation: {deny_url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        // Leaked so the raw response outlives the helper's borrow.
        let redirect: &'static str = Box::leak(redirect.into_boxed_str());
        let (fixture_url, fixture) = serve_once(redirect);

        // The real production client, with the real production policy.
        let refusal: RefusalSlot = Arc::new(Mutex::new(None));
        let client = build_client(&UrlPolicy::default(), "text", &refusal).expect("build client");
        let error = client
            .get(&fixture_url)
            .send()
            .expect_err("a redirect to an unapproved host must fail the request");

        fixture.join().expect("fixture thread");
        // Give the counter its idle window to observe a late connection.
        std::thread::sleep(Duration::from_millis(2600));

        let hits = deny_hits.lock().map(|c| *c).unwrap_or(usize::MAX);
        assert_eq!(
            hits, 0,
            "the refused destination was contacted {hits} times"
        );

        // The refusal is surfaced by type, not as reqwest's opaque redirect error. Cloned out of
        // the slot so the guard is dropped before `send_error` takes the same lock.
        let (typed_code, typed_message) = {
            let slot = refusal.lock().expect("refusal slot");
            let typed = slot.as_ref().expect("a typed policy refusal was recorded");
            (typed.code(), typed.message().to_string())
        };
        assert_eq!(typed_code, ErrorCode::ManifestInvalid);
        // The refusal names the offending destination and the reason it was not approved. Which
        // rule fires first (non-default port here, host allowlist for a clean host) is an
        // implementation detail; both are refused before contact.
        assert!(
            typed_message.contains("refusing redirect") && typed_message.contains("127.0.0.1"),
            "unexpected refusal: {typed_message}"
        );
        // `reqwest` reports a stopped redirect chain opaquely, which is why `send_error` prefers
        // the recorded refusal. This is the exact call `download_one` makes on a send failure.
        let file = ManifestFile {
            path: "tokenizer.json".to_string(),
            url: fixture_url.clone(),
            sha256: String::new(),
            bytes: 0,
        };
        let surfaced = send_error(&refusal, "text", &file, error);
        assert_eq!(surfaced.code(), typed_code);
        assert!(
            surfaced.message().contains("refusing redirect"),
            "unexpected surfaced error: {}",
            surfaced.message()
        );
    }

    #[test]
    fn an_unsafe_initial_url_never_reaches_the_server() {
        // No client is built and no socket is opened for a URL the policy refuses.
        let (port, hits) = count_connections(1200);
        let hostile = format!("http://127.0.0.1:{port}/payload.bin");
        let error = UrlPolicy::default()
            .check(&hostile)
            .expect_err("a plain-http url must be refused");
        assert_eq!(error.code(), ErrorCode::ManifestInvalid);
        std::thread::sleep(Duration::from_millis(1300));
        let seen = hits.lock().map(|c| *c).unwrap_or(usize::MAX);
        assert_eq!(seen, 0, "a refused initial url opened {seen} connections");
    }

    /// Representative end-to-end proof of the real deliverable: the production `download_one`
    /// client, with the production redirect policy, fetching one small pinned public file and
    /// verifying its digest.
    ///
    /// `#[ignore]`d because it needs network access. Run explicitly:
    /// `cargo test --lib download::tests::live -- --ignored --nocapture`
    #[test]
    #[ignore = "requires network access to the approved model distribution hosts"]
    fn live_downloads_and_verifies_one_pinned_tokenizer() {
        let manifest = crate::Manifest::bundled().expect("bundled manifest");
        let file = manifest
            .text
            .files
            .iter()
            .find(|f| f.path == "tokenizer.json")
            .expect("the pinned text tokenizer");
        let out_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/inference/hardening/live-tokenizer");
        let _ = fs::remove_file(out_dir.join(&file.path));
        let _ = fs::remove_file(partial_path(&out_dir.join(&file.path)));

        let target = out_dir.join(&file.path);
        let mut progress = |p: ModelProgress| {
            println!("[live] {} {}", p.downloaded_bytes, p.message);
        };
        download_one(
            file,
            &target,
            &manifest.text.id,
            0,
            file.bytes,
            &mut progress,
        )
        .expect("production download_one must fetch and verify the pinned tokenizer");

        let size = fs::metadata(&target).expect("downloaded file").len();
        assert_eq!(size, file.bytes, "downloaded size differs from the pin");
        let digest = sha256_file(&target).expect("hash the downloaded file");
        assert_eq!(
            digest, file.sha256,
            "downloaded digest differs from the pin"
        );
        // No partial left behind: a verified download is renamed, not copied.
        assert!(
            !partial_path(&target).exists(),
            "a .part file survived a verified download"
        );
        println!("[live] verified {} sha256={digest} bytes={size}", file.path);
    }
}
