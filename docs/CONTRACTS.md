# Shared implementation contracts

The coordinator owns this contract.
Builders must report proposed changes before altering another lane's interfaces.

## File ownership

- UI builder: src/**, index.html, tests/ui/**, public/** excluding copied reference assets, package.json, pnpm-lock.yaml, tsconfig*.json, vite.config.ts, and eslint.config.js.
- Backend builder: src-tauri/**, backend integration tests, excluding root frontend manifests.
- Inference builder: crates/inference/** and model-setup tooling under scripts/models/**.
- Coordinator: root manifests/configuration, docs/**, scripts/verification/**, GitHub tracking, integration, commits.

## Tauri commands

Use snake_case command names and camelCase JSON fields.
Every result must be serializable and every failure must have a user-actionable message.
Use the independent application identifier com.zeeshanhaque.heftysearch.
Never reuse com.heftysearch.app, the reference application's Hefty data directory, its keychain service, or its process/IPC names.
Support an explicit project-local test data root so native acceptance runs never read or overwrite an existing personal index.

- get_state: folders, indexing status/progress/errors, model readiness, settings.
- add_folders: paths selected by the native picker; returns updated state.
- remove_folder: folder id; removes only index records, never originals.
- search: query plus optional kind/sort/folder filters; returns grouped-compatible results and semantic readiness.
- pause_indexing and resume_indexing: return updated state.
- get_preview: result id; returns metadata and bounded preview content or authorized local URL.
- open_file, reveal_file, copy_path, rename_file: result id, with new name only for rename.
- image_search: explicitly selected image or captured screenshot; same result contract.
- get_model_status and prepare_models: model readiness/progress, no silent fallback.
- update_settings: indexing mode, theme, reduced motion, Backpack and opt-in people controls.

### Native wire boundary

Tauri arguments use the Rust command parameter names, not only the fields inside a request struct.
The search command takes a query object, so its envelope is `{ "query": { "query": "text", "kind": "photo", "folderId": "selected-id", "sort": "best", "limit": 50, "offset": 0 } }` with optional filters omitted when unused.
The image_search command takes a request object, so its envelope is `{ "request": { "imagePath": "explicitly-selected-file", "screenCapture": false } }`.
Result actions use resultId, folder removal uses folderId, and rename requires an explicit newName collected from the user before dispatch.
Do not mistake a passing synthetic Backend adapter test for passing production Tauri argument deserialization.
Capture frontend-emitted envelopes and validate them through actual command deserialization in the native integration gate.
update_settings accepts a patch of user-editable settings and must preserve omitted values atomically on the backend, returning the full authoritative AppState.
Do not implement partial settings updates by fetching and resending an entire stale settings object from the frontend.
Backend-derived capabilities such as peopleSupported are not user-editable patch fields.

## Search result

Each result contains id, path, name, kind, score, matchType, snippet, optional thumbnailUrl, and optional timestampSeconds.
Kinds are photo, video, audio, and document.
SearchResponse contains query, results, total, semanticReady, and warnings.
Scores are ranking values, not calibrated probabilities.
The backend must not accept arbitrary source paths for result actions; resolve the result id against indexed records.

semanticReady is true only when the applicable verified model is loaded, this request generated a finite nonzero embedding of the expected dimension, and current-model indexed vectors were actually scored.
A loaded model with no indexed vectors does not satisfy this predicate.
Include appliedRetrieval lanes and warnings where practical; a lexical-only pass must explicitly report semanticReady false.
Screenshots belong to the photo kind, with OCR as an additional text retrieval lane.
Visual queries use the paired visual text tower; document queries use the document encoder's trained query prefix.

Do not compare raw similarity scores across embedding spaces.
Fuse lexical, visual, and document ranked candidates with reciprocal rank fusion using k=60 and equal lane weights initially.
Apply kind, folder, and date constraints before ranking each lane.
Sort best by fused rank, then stable result id; newest/oldest use source modification time with result id as a stable tie-breaker.
Group the same file's text/visual hits while preserving distinct timestamped occurrences for media.
Tune fusion only with recorded labelled queries and a lexical-only baseline.

## Frontend state

AppState contains folders, indexing, models, settings, errors, and the additive corpusRevision publication signal.
corpusRevision is a nonnegative process-lifetime index-publication generation, not a persisted clock or filesystem watcher.
Repeated state polls and settings-only changes do not increment it.
Frontend consumers accept a missing legacy signal and retain indexing-status transition fallback.
Changed valid revisions must refresh the current scope-safe query and invalidate older responses even when status stays completed or idle between polls.
Folder summaries contain id, path, fileCount, and status.
Indexing contains status, processed, total, currentFile, elapsedSeconds, filesPerSecond, and errors.
Model status contains ready, downloading, progress, and an actionable message.
The UI must handle unavailable or evolving backend state without pretending it is a completed search.

## Timestamped media preview

PreviewPayload may additionally contain timestampSeconds and thumbnailUrl.
A zero timestamp is a real seek position; an absent timestamp is not implicitly zero.
An authorized media occurrence returns only its selected cached transcript span through the bounded preview-text helper.
Bare media identifiers do not invent a whole-file transcript aggregation policy, and textless frame occurrences do not invent speech.
Media duration never substitutes for createdAt.

Source URLs contain encoded opaque record/occurrence identifiers, never caller-supplied absolute paths.
macOS uses hefty-media://localhost and Windows uses the corresponding hefty-media.localhost HTTP mapping.
The frontend vets that exact source scheme/host/path separately from image poster URLs and preserves percent-encoded occurrence separators.
The native handler re-resolves selected-root ownership for each request and supports bounded GET, HEAD, and single byte ranges.
Admission is acquired before spawning a worker; helper-only concurrency limits do not establish bounded production thread creation.
No broad file permission, remote playback fallback, socket service, or CORS wildcard is required.

Cached JPEG poster input is capped at 512 KiB before encoding; larger data is omitted rather than truncated.
Seek occurs once for the current source after metadata is known, without autoplay or resetting user position on timeupdate.
Invalid or out-of-duration offsets produce a visible explanation rather than a silent clamp.
Browser loopback decoding, Rust helper delivery, and MockRuntime metadata serialization remain separate checks until a continuous native playback workflow is executed.

## Inference Rust API

The crate package is hefty-inference and its Rust module is hefty_inference.
InferenceEngine::new(model_root: PathBuf) constructs an unloaded engine.
status(&self) returns ModelStatus with ready, downloading, progress, and message fields using camelCase serialization.
load(&mut self) returns Result<(), InferenceError>.
embed_visual_query(&mut self, text: &str), embed_image(&mut self, path: &Path), embed_text_query(&mut self, text: &str), and embed_document(&mut self, text: &str) return Result<Vec<f32>, InferenceError>.
prepare_models(model_root: &Path, progress: impl FnMut(ModelProgress)) returns Result<(), InferenceError> and verifies every required download.
ModelProgress has downloaded_bytes, total_bytes, and message fields.
The backend builder must adapt to those signatures rather than edit the inference crate.
Model download must use pinned manifest digests and remain separate from ordinary search execution.
Inference status.ready means valid sessions are loaded in memory, not that every cached file was just rehashed.
Reverify pinned cache digests on load; do not hash the full model cache on every progress poll.
Search semanticReady remains the stronger per-request predicate defined above.

The mutable engine is serialized behind a dedicated inference worker or mutex.
Do not hold database locks during model loading, inference, downloads, OCR, or extraction.
Indexing yields between files/chunks so search is not indefinitely queued behind a full library pass.
Do not run inference on the native UI event loop.

## Stable errors

Native command errors should serialize code, message, and retryable fields.
Required categories are model_missing, model_invalid, checksum_mismatch, download_failed, permission_denied, unsupported_format, resource_limit, extraction_failed, index_corrupt, key_unavailable, invalid_path, rename_collision, and cancelled.
Human messages may change; tests assert stable codes and user-actionable behavior.
Never log keys, full document contents, or raw private search requests.

Current native HeftyError instead serializes kind, message, action, path, and detail, with camelCase ErrorKind values.
Inference errors retain their separate typed ErrorCode mapping.
The native code/retryable requirement above is not yet implemented by the current envelope; successful kind-based transport tests do not establish that missing contract.
Preserve the actual kind/action fields while resolving this gap rather than silently changing existing consumers or treating messages as stable codes.

## Resource limits

Initial safety limits are policy bounds, not measured performance claims.
Process one indexing file at a time until measured concurrency justifies more.
Text previews are limited to 64 KiB and inline thumbnail payloads to 2 MiB.
Document containers are limited to 64 MiB compressed, 128 MiB total expanded content, 512 entries, and one archive level.
Decoded images must have explicit pixel and allocation limits; initial limits are 64 megapixels and 256 MiB.
Ordinary extraction has a 30-second deadline and OCR a 60-second deadline.
If an in-process extractor cannot be interrupted, report that limitation and isolate it before calling the hard deadline verified.
Indexing processed counts terminally handled files, including surfaced failures; total counts discovered eligible files.
Track failed and skipped counts separately instead of implying every processed file was indexed successfully.
Media fixture seek tolerance starts at two seconds and is measured against annotated source timestamps.

## Encryption and recovery

Use XChaCha20-Poly1305 or AES-256-GCM with OS-generated random nonces, a 256-bit key, and authenticated version/record identity metadata.
Encrypt source paths/names, extracted text/OCR/transcripts, embeddings, face templates, and sensitive job metadata in all durable stores, including SQLite WAL and vector sidecars.
Do not persist a plaintext FTS index; rebuild it in memory or use a correctly encrypted SQLite database.
Store the encryption key only through OS-protected secret storage; tests use an injected ephemeral key.
Key loss or authentication failure returns key_unavailable or index_corrupt and offers an explicit rebuild/reset action.
Do not silently discard corrupt rows or create a replacement key over an existing encrypted index.
Inspect all durable data files, WAL/SHM where relevant, sidecars, and app logs for fixture content leakage.

## Paths, consent, and nested roots

Normalize paths using platform filesystem semantics and retain the display path separately.
Reject traversal and relative source paths, and canonicalize/re-authorize every source-file action.
Do not follow internal symlinks outside selected canonical roots.
Associate files with every selected owning root so removing a parent does not remove a separately selected nested library.
Rename rejects empty names, dot/dot-dot, separators, NUL/control characters, drive prefixes, Windows reserved device names, and Windows trailing dots/spaces.
Detect filesystem-appropriate case-insensitive collisions before mutation and never overwrite another source.
Backpack stores references only, re-authorizes actions, and its clear operation affects the shelf only.
Folder selection, screenshot capture, clipboard-image access, face registration, and face-data deletion require explicit user actions.
Global hotkeys must be rebindable and conflicts visible; do not steal Windows Alt+Space silently.

## Model manifest

Commit the inference crate's versioned manifest with model id/revision, licence reference, files/HTTPS URLs/SHA-256, expected dimensions, input names/dtypes, tokenization, and preprocessing.
Reject empty digests and filenames escaping model_root.
Allow downloads only from documented upstream HTTPS model/CDN hosts, including verified redirect destinations.
Download to a partial file and atomically publish only after checksum verification.
Model changes invalidate/re-embed incompatible index vectors using an explicit model identity.
