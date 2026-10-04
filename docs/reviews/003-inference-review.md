# Inference review (fresh Muse critic, 2026-10-04)

Scope: `crates/inference/**` read-only against `docs/CONTRACTS.md`, `docs/ACCEPTANCE.md`, `docs/verification/006-inference-handoff.md`.
Own paths only: this file plus `.local/review-inference/**`.
No source edits, no model downloads, no commits, no other-lane paths touched.

Verdict: PASS for the inference core (real local embeddings, pinned verified models, typed failures).
Desktop indexing, fusion, reference parity, Windows, and audio/video/people remain out of scope and unproven by this review.

## What was executed (not claimed)

Offline unit suites with an isolated target dir (`CARGO_TARGET_DIR=.local/review-inference/target`, `CARGO_BUILD_JOBS=2`, project-local `TMPDIR`).
`cargo test --manifest-path crates/inference/Cargo.toml --test unit --test preprocess`: 20 plus 9 passed, 0 failed.
`cargo clippy --manifest-path crates/inference/Cargo.toml --all-targets -- -D warnings`: clean, no warnings.
`cargo test --manifest-path crates/inference/Cargo.toml --test real_models -- --nocapture`: 7 passed, 0 failed in 1059 s (parallel 5 GB rehash plus session loads under JOBS=2; time is observation only).
Standalone audit harness `.local/review-inference/src/main.rs` (references the read-only `hefty-inference` crate by path, writes nothing outside its own dir): full log in `.local/review-inference/audit-smoke.log`, exit 0, second run reproduced.

## Measured real-model results (my runs, not builder claims)

Manifest identity from the compiled bundle: visual `siglip2-so400m-patch16-256` rev `7881d8f282cbd7cdeac1aca6bed493a36d58e713`, text `snowflake-arctic-embed-m-v1.5` rev `e58a8f756156a1293d763f17e3aae643474e9b8a`.
All six file digests independently confirmed against upstream: five Hugging Face LFS oids match the pinned sha256 plus sizes via `paths-info`, and the non-LFS Arctic `tokenizer.json` downloaded 711649 bytes hashing to the pinned `91f1def9...`.
Upstream `preprocessor_config.json` from both the ONNX Community repo and the pinned google repo agree: 256x256, resample 2 (Pillow BILINEAR), rescale 1/255, mean and std 0.5.
The manifest pins exactly those values and the code maps `bilinear` to `FilterType::Triangle` (image-crate bilinear).
Visual acceptance: query `a blue planet viewed from space with swirling white clouds` embeds to dim 1152, L2 1.000000, finite.
Cosines: `visual-003.jpg` (NASA photo) +0.130706 versus `visual-002.png` -0.042353 and `visual-001.png` -0.070181.
The photo ranks first with a clear margin over both geometric distractors.
Lexical baseline: no multi-character query word appears as a filename token in any of the three neutral names, so filename matching cannot explain the ranking.
Text space: real `field-notes.md` text embeds to dim 768, L2 1.000000.
On-topic queries score +0.660501 (`yellow sunflowers beside a pond`) and +0.502858 (`botanical garden flowers`); off-topic queries score +0.481100 and +0.447971.
Query prefix is applied and measurable: `cosine(document, prefixed query)` is 0.375726 for identical input text.
Spaces are distinct (1152 versus 768) and cannot be silently mixed.
Negatives are typed, never silent: empty visual and document input return `emptyInput`, a missing image returns `imageDecodeFailed` naming the path, and embedding on an unloaded engine returns `notLoaded`.
Builder suite independently reproduced: visual separation 0.1957 versus -0.0233, text separation 0.5014 versus 0.3584, prefix effect 0.3757, corruption plus truncation plus stub-size rejection, missing-file and unloaded typed errors, deterministic repeat inference.
The suite's corruption test copied only the 711 KB tokenizer into builder-owned scratch; no real model byte was flipped, moved, or deleted.
My audit likewise never wrote to `models/`.

## Security and contract audit (source-inspected)

Downloads go only to `https://huggingface.co` resolve URLs pinned with full 40-char revisions; every file carries a 64-char lowercase sha256 plus nonzero size; empty digests and `..` or absolute paths are rejected by `validate_spec`.
`load` re-hashes every file on every call before opening any session; a corrupt cache is reported, never used.
`verify_spec_files` plus `verify_all` run before session creation, and `prepare_models` streams to `.part`, resumes with `Range`, restarts cleanly when the server ignores `Range`, checks byte counts, verifies the digest, and only then atomically renames.
A size-correct stub still fails as `checksumMismatch`.
Status messages name `prepare_models` and the actual model ids.
Tokenizer handling is explicit truncation to the pinned budget (64 visual with lowercase normalization, 512 text with the trained query prefix on queries only); batch size is 1 so no padding tokens are needed and the all-ones mask is correct for the unpadded input.
`encode` uses `add_special_tokens=false` for both towers; separation and prefix tests pass, so behavior is consistent with the converted exports, though this choice is load-bearing and must be re-proven if the exports ever change.
Image decode is bounded twice (declared dimensions before allocation, decoded dimensions after) with `ImageTooLarge` instead of silent downscale, plus a decoder allocation cap derived from `max_input_pixels`.
Output vectors are dimension-checked against the manifest, rejected when zero or non-finite, and L2-normalized; `cosine_similarity` panics on dimension mismatch rather than returning a cross-space number.
Sessions are CPU-only (`ort` without GPU features) with intra-op threads clamped to 4; no GPU behavior is claimed.
Licences are declared as `Apache-2.0` with upstream card URLs for public Hugging Face models; no reference-app assets are referenced or copied.
Error codes serialize to the stable camelCase wire names the contract requires.

## Findings (severity-ranked)

Low: `ImagePreprocess.resample` doc comment in `crates/inference/src/manifest.rs` says only `bicubic` is implemented, but `filter_for` supports `bilinear`, `nearest`, and `bicubic`, and the manifest pins `bilinear`.
The comment is stale, not a behavior bug.
Low: `download_one` enforces no host allowlist and no redirect-destination check in code; it trusts the compiled-in manifest URLs and reqwest default redirect following.
Integrity is still fully covered because any redirected bytes must match the pinned sha256 before rename, so the residual risk is request metadata only.
A code-level host assertion would make the contract self-enforcing.
Low: `status().ready` stays true once sessions are loaded and does not re-verify files; post-load tampering surfaces only on the next `load`.
This matches the engine API (readiness means loaded), and the backend `semanticReady` predicate must still check per-request embedding success, but the distinction should stay explicit at the bridge.
Note (not a finding): offline behavior after load was verified by code-path inspection only (no network client exists outside `download_one`); no live network-denied run was attempted, so offline operation is established by construction, not by a denial test.
Note: single-run timings (load about 21 s, full real suite 1059 s under constrained jobs) are observations, not benchmarks.

## Boundary

Crate-level real embeddings do not prove backend indexing, per-request `semanticReady` wiring, fusion with `k=60`, persistence across restart, OCR lanes, media timestamps, or offline app behavior.
Those belong to the backend and UI lanes and their own reviewers.
No acceptance is based on a readiness flag, a builder claim, or a fabricated vector: every number above was measured in my runs or fetched from upstream in this session.

## Biggest gap

The remaining risk is integration, not inference math: the verified 1152-dim and 768-dim spaces, digests, preprocessing, and failure taxonomy are sound, but nothing here shows the Tauri bridge requesting the right tower per lane, scoring current-model vectors per request, or refusing `semanticReady` when vectors are absent.
Backend review must close that gap with a live indexed-library run before any semantic-search acceptance.
