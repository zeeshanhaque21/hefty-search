use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::error::{ErrorCode, InferenceError};
use crate::hash::sha256_file;
use crate::manifest::{Manifest, ModelSpec};
use crate::types::ModelProgress;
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

    let client = reqwest::blocking::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| {
            InferenceError::new(
                ErrorCode::DownloadFailed,
                format!("cannot create HTTP client for {model_id}: {e}"),
            )
        })?;

    let mut request = client.get(&file.url);
    if offset > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let mut response = request.send().map_err(|e| {
        InferenceError::new(
            ErrorCode::DownloadFailed,
            format!("cannot fetch {} for {model_id}: {e}", file.url),
        )
    })?;
    if !response.status().is_success() {
        return Err(InferenceError::new(
            ErrorCode::DownloadFailed,
            format!(
                "downloading {} for {model_id} returned HTTP {}. Check network access to huggingface.co.",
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
        let read = response
            .read(&mut buffer)
            .map_err(|e| {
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
                format!("cannot truncate {} to resume at {offset}: {e}", path.display()),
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
            format!("cannot reopen {} to hash the resumed prefix: {e}", path.display()),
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
                format!("cannot read {} to hash the resumed prefix: {e}", path.display()),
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
pub(crate) fn normalize_checked(mut vector: Vec<f32>, what: &str) -> Result<Vec<f32>, InferenceError> {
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

