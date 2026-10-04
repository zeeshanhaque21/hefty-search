# Build plan

## Approved intent

Build a local-first cross-platform desktop search app for personal use.
Match Hefty's observable appearance and app features, excluding commercial trials, payments, and licensing.
Deliver photos, screenshots, documents, and invoices first, followed by audio, video, and remaining parity features.
Validate on macOS; Windows runtime testing is deferred, not claimed complete.
Download models once with pinned checksums; subsequent indexing and search must be offline.

## Implementation lanes

1. Frontend: floating search panel, horizontal result groups, keyboard navigation, filters, previews, indexing/settings, Backpack, and actionable error states.
2. Backend: Tauri desktop integration, selected-folder indexing, document/OCR extraction, hybrid retrieval, persistent jobs, recovery, source-file actions, and storage privacy.
3. Inference: portable local visual/text encoders, model setup/status/checksums, image preprocessing, tokenization, and explicit unavailable-model errors.
4. Integration: macOS app launch, representative real end-to-end fixtures, independent Muse review, regression fixes, packaging, and issue updates.
5. Media/parity: timestamped audio/video, image queries/screenshot capture, opt-in people search, and verified visual refinement.

## Completion gates

- A representative small sample must index and return real semantic photo, OCR screenshot, and invoice/document matches through the application before any large run.
- Restart, interrupted indexing, pause/resume, deletion, empty libraries, malformed files, and model failure must have regression coverage.
- Indexing must not mutate originals or automatically fetch cloud placeholders.
- Sensitive index content and vectors must not be stored as unprotected plaintext.
- UI must be usable with keyboard navigation and show precise missing-model or indexing errors.
- Type checks, Rust checks, lint, unit/integration tests, native build, and a real macOS UI smoke must run.
- Independent Muse review must inspect actual artifacts and runnable checks; findings require fixes and re-review.
- GitHub issues must distinguish completed, partial, blocked, and Windows-unverified work.

## Known blockers and unknowns

The installed reference app is Hefty Search 1.3, build 3, and currently blocked by an activation error.
Most layout constants and live states have not been visually verified.
Exact appearance remains a reference acceptance gate, not something static symbols can establish.
The user's actual library size and content languages remain unknown.
Model and vector performance targets will be established from measured fixtures rather than vendor claims.

## Execution policy

The coordinator owns integration, shared configuration, documentation, issue updates, and commits.
Concurrent builders have disjoint file ownership and may not revert or fix another lane's files.
Changes are pushed incrementally to a draft PR, with presentability checked after pushes.
All task artifacts live in this repository or its leased worktrees.
