# Contract review 000: design and acceptance gate (source-independent)

## Verdict

CONDITIONAL FAIL as a build-to contract set.
The five versioned docs state the right architecture and the right offline privacy posture.
They are not yet tight enough to build against without false passes.
No source, test, or runtime artifact was inspected for this review.
This report is not final source approval and not runtime approval.
A later fresh Muse worker must review actual code and test evidence.

## Scope of this review

Only docs/PLAN.md, docs/RFC-001-local-search.md, docs/CONTRACTS.md, docs/ACCEPTANCE.md, and docs/STATUS.md were reviewed.
Builder-owned source paths were intentionally not inspected.
No git mutation, external call, or model call was made.
Security-review lens was applied to contracts, not to implementation.

## P0: acceptance is currently undecidable

### P0-1: semanticReady has no definition (CONTRACTS.md Search result, ACCEPTANCE.md Representative fixture)

The contract returns semanticReady but never defines when it becomes true.
Partial model readiness creates a false completion trap where lexical results pass as semantic proof.
RFC-001-local-search.md warns against this presentation failure but gives no testable predicate.
Fix narrowly by defining semanticReady as all required manifest models loaded plus a startup self-check embedding with expected dimension and nonzero norm.
Require SearchResponse.warnings to use a closed enum including semantic-degraded, ocr-unavailable, and media-transcription-unavailable.
Require the representative fixture to include one query with no lexical overlap that only semantic retrieval can satisfy.

### P0-2: fusion has no contract (RFC-001-local-search.md Architecture, CONTRACTS.md search)

The RFC requires separate visual and text spaces with calibrated fusion.
CONTRACTS.md defines scores as uncalibrated ranking values and search as returning grouped-compatible results.
No fusion weights, score normalization, per-modality contribution, grouping schema, or sort stability rule is specified.
Two builders can each satisfy their local contract while combined ranking remains arbitrary.
Fix narrowly by specifying the fusion inputs logged per query, the score range per modality, the tie-break rule, and who groups results.
Verification output should record modality contributions even if the UI only shows one score.

### P0-3: bounded handling has no bounds (RFC-001-local-search.md Storage and file safety, ACCEPTANCE.md Reliability)

Oversized files, malformed archives, unsafe filenames, external links, cloud placeholders, and preview bounds are all named without numeric or behavioral limits.
Bounded preview content, bounded indexing unit for pause and resume, timestamp tolerance, fileCount semantics, and total discovery semantics are missing.
Fix narrowly by adding one bounded-constants table to CONTRACTS.md with initial values for preview bytes, per-file timeout, max extracted text, max archive depth, and timestamp tolerance.
ACCEPTANCE.md already says transcription tolerance is measured, so mark initial values as placeholders to be confirmed by fixture measurement.
Define processed and total as discovered files versus completed records, and define fileCount as indexed records rather than live filesystem count.

### P0-4: error contract is message-only (CONTRACTS.md Tauri commands, ACCEPTANCE.md Privacy and safety)

Every failure must have a user-actionable message, but no stable error code, correlation id, or redaction rule exists.
Tests cannot distinguish a transient model failure from index corruption or a permission denial.
Fix narrowly by adding a closed error-code enum shared by backend and frontend, with one actionable message per code.
Require logs to redact queries, paths, and document phrases by default.

## P0: unsafe or missing safety invariants

### P0-5: encryption scope and failure mode are incomplete (RFC-001-local-search.md Storage and file safety, ACCEPTANCE.md Privacy and safety)

Authenticated encryption and OS key storage are required, which is correct.
The algorithm family, key derivation, nonce handling, rotation, key-loss behavior, and exact coverage are absent.
Coverage must explicitly include vectors, metadata, thumbnails, FTS content, WAL files, backups, and logs.
The plaintext-grep acceptance check must cover every persistent artifact, not only the main database file.
Failure to open the OS keychain or to authenticate ciphertext must fail closed with an actionable error and must never silently fall back to plaintext or empty results.
Fix narrowly by naming the AEAD construction, keychain service scope, key-loss behavior, and the full file list covered by the no-plaintext grep.

### P0-6: path safety lacks normalization rules (RFC-001-local-search.md Storage and file safety, CONTRACTS.md add_folders and remove_folder)

Canonicalized paths and symlink handling are required without specifying normalization.
macOS Unicode normalization, case-insensitive collisions, trailing separators, private path symlinks, nested roots, and new-name traversal are unspecified.
ACCEPTANCE.md says folder removal never deletes nested separately selected folders, but CONTRACTS.md remove_folder takes only one folder id with no overlap rule.
ACCEPTANCE.md says rename is confined, collision-safe, and index-reflected, but CONTRACTS.md rename_file takes only result id plus new name with no sanitization rule.
Fix narrowly by specifying canonicalization, symlink resolution at selection time and at job time, nested-root retention behavior, rename confinement to the indexed parent, filename sanitization, and case-insensitive collision handling.

### P0-7: result-id authorization is good but preview and open behavior need bounds (CONTRACTS.md Search result and get_preview)

Resolving backend actions by result id rather than accepting arbitrary paths is the correct control.
Preview still permits either bounded content or an authorized local URL without a scheme, lifetime, or content-type rule.
Open and reveal execute OS handlers, so unsupported or malformed files need an explicit preview-only path.
Fix narrowly by defining the local URL scheme, forbidding direct filesystem path echo to the renderer, setting preview MIME and size caps, and requiring malformed and unsupported fixtures to remain preview-safe.

## P1: contradictory or brittle interfaces

### P1-1: InferenceEngine uses exclusive borrowing (CONTRACTS.md Inference Rust API)

All embedding methods take &mut self on one engine instance.
That shape conflicts with concurrent backend indexing unless the backend adds pooling or serialization.
The backend builder is told to adapt rather than edit the crate, so this coupling will surface late as throughput failure or lock contention.
Fix narrowly by specifying thread-safety expectations, such as one engine per worker, an explicit pool size, or a Send-safe wrapper owned by the backend.
Also specify embedding dimension checks, L2 normalization expectations, token limits, image preprocessing size, ModelProgress indeterminate-total behavior, prepare_models cancellation, and InferenceError variants.

### P1-2: visual query naming is ambiguous (CONTRACTS.md Inference Rust API)

embed_visual_query takes text while embed_image takes a path, alongside embed_text_query and embed_document.
Reviewers cannot tell whether visual query means text embedded into visual space or something else.
Fix narrowly by documenting the intended modality mapping and the expected use of each method in fused search.

### P1-3: model manifest contract is referenced but not located (CONTRACTS.md Inference Rust API, ACCEPTANCE.md Privacy and safety)

Pinned digests and verification are required, but manifest path, schema, hash algorithm, empty-hash rejection, allowlisted download endpoints, and per-model required-versus-optional status are absent.
ACCEPTANCE.md correctly says cached downloads need nonempty pinned hashes, but CONTRACTS.md prepare_models only says it verifies every required download.
Fix narrowly by pointing to one manifest file, naming hash algorithm and endpoint allowlist, defining ModelStatus per model, and rejecting empty hashes as corrupt rather than ready.

### P1-4: model download separation needs an enforcement rule (CONTRACTS.md get_model_status and prepare_models)

Downloads must remain separate from ordinary search execution.
No contract says whether search blocks, returns degraded lexical results, or refuses while models are incomplete.
Fix narrowly by stating that search returns semanticReady false with a named warning during download, and that indexing may extract lexical and OCR content but must not mark semantic vectors complete.

### P1-5: missing global-shortcut and Backpack contracts (CONTRACTS.md Tauri commands and Frontend state, ACCEPTANCE.md Interface)

ACCEPTANCE.md requires global shortcut access, dismissal without stopping indexing, Backpack behavior, opt-in people controls, reduced motion, and theme behavior.
CONTRACTS.md has no shortcut registration command, no Backpack data model, no drag-out contract, and no consent-storage contract.
ACCEPTANCE.md wisely warns that Backpack must not imply external dragging works before verification.
Fix narrowly by adding shortcut ownership, Backpack item schema with id-based references, drag-out verification precondition, and opt-in consent storage with face-embedding encryption scope.

### P1-6: screenshot kind is undefined (CONTRACTS.md Search result, CONTRACTS.md image_search)

Kinds are photo, video, audio, and document, but the representative fixture and image_search emphasize screenshots and OCR images.
Fix narrowly by stating whether screenshots are photo-kind with an OCR matchType or a separate declared kind, and by bounding image_search input size and format.

## P2: Windows, reference, and corpus unknowns that must stay explicit

### P2-1: Windows architectural requirement lacks a static gate (PLAN.md, STATUS.md, RFC-001-local-search.md Visual contract)

Deferring Windows runtime testing is an explicit user decision and is correctly recorded.
The cross-platform constraint not to depend on AppKit outside macOS adapters has no enforcement mechanism.
Fix narrowly by adding a static check such as forbidden AppKit imports outside the macOS adapter path plus a path allowlist for platform code.

### P2-2: reference appearance remains blocked and must remain a gate (PLAN.md Known blockers, STATUS.md Lanes, ACCEPTANCE.md Interface)

Reference activation is blocked and exact geometry is unverified.
ACCEPTANCE.md correctly distinguishes measured fidelity from inferred design.
Do not allow builders to claim visual parity from static symbols alone.
Fix narrowly by requiring live reference screenshots, named measured constants, and a per-surface measured-versus-inferred table before closing the parity epic.

### P2-3: corpus scale and languages are unknown (PLAN.md Known blockers)

Library size, content languages, OCR language packs, tokenizer coverage, and performance targets are unknown.
Fix narrowly by treating current bounds as fixture-derived placeholders, recording OCR language scope in the manifest, and refusing to set global latency targets until fixture measurements exist.
Do not revert approved scope to keyword-only search as a way to avoid this uncertainty.

## Unknowns versus bugs

Unknowns include reference geometry, personal corpus scale, content languages, vector implementation choice, transcription quality, timestamp tolerance, and performance targets.
These require measurement and must remain open gates rather than assumed values.
Bugs in the contract set include undefined semanticReady, missing fusion behavior, message-only errors, exclusive-borrow inference concurrency, missing manifest schema location, missing encryption coverage, and missing rename and nested-root rules.
Those can be fixed by editing CONTRACTS.md and ACCEPTANCE.md without new measurements.

## What would make full acceptance honestly decidable

Require a pre-registered fixture manifest with expected source ids and phrases before indexing.
Require one semantic-only query, one OCR-phrase query, and one invoice-phrase query through the native app.
Require corruption, restart, interruption, pause and resume, deletion, empty library, malformed file, missing model, and invalid embedding regression cases.
Require source checksums unchanged after index, search, preview, and Backpack operations.
Require a verification log under docs/verification with exact commands and outcomes for type checks, Rust checks, lint, unit and integration tests, native build, and macOS UI smoke.
Require GitHub issues to label completed, partial, blocked, and Windows-unverified work separately.
Require a second fresh Muse review of actual source and test evidence after fixes, followed by re-review if high-severity correctness, privacy, or data-loss findings appear.

## Security-review notes applied at contract level

Input validation needs filename, archive-depth, file-size, MIME, and image-input bounds before implementation progresses.
Secrets handling correctly points to OS-protected storage, but keychain scope, rotation, and plaintext-fallback prohibition need explicit contract language.
Sensitive-data exposure needs a closed list of encrypted artifacts plus log redaction for queries, paths, thumbnails, and document phrases.
Dependency and model supply chain needs manifest digests, endpoint allowlist, license notices, and no redistribution of proprietary weights.
Rate and resource limits need per-file timeouts, extraction caps, and indexing backpressure so one hostile file cannot stall the library.
