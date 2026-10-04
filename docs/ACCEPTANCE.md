# Acceptance criteria

## Representative fixture

Use original project-local fixture files, not the user's personal library.
Include a photo with a labelled visual subject, a screenshot-like image containing a unique phrase, a text PDF/invoice, a DOCX, a Markdown file, and an empty/malformed file.
Record expected source ids and phrases before indexing.
The delivered native app must index these files and return a real semantic photo result, an OCR-content result, and document/invoice results.
Mock UI data is useful for component tests but is not end-to-end proof.
At least one semantic query must describe visible content absent from the filename and extracted text.
Record the real loaded model identity, applied retrieval lane, and candidate scoring for that query.
A semanticReady flag alone is not acceptance evidence.

## Privacy and safety

Search and indexing send no file data, paths, queries, or vectors to a remote service.
Only explicit model preparation may contact allowlisted distribution endpoints.
Cached downloads require nonempty pinned hashes and failed downloads never become ready models.
Selected roots constrain indexing, previews, and result actions.
Source checksums remain unchanged after indexing, search, preview, and Backpack operations.
An intentional rename must be explicit, confined to the indexed parent, collision-safe, and reflected in the index.
Persistent index files must not contain fixture paths or unique document phrases in plaintext.
Inspect persistent SQLite files, WAL/SHM where relevant, vector/job sidecars, caches, and application logs, not only the primary database.
Authenticated ciphertext corruption must produce an actionable failure.
Face registration, screenshot permissions, and deletion require explicit user actions.

## Reliability

Restart preserves the library, settings, and encrypted records.
An interrupted file job is re-queued without duplicating finished records.
Pause stops taking new work and finishes or checkpoints the current bounded unit.
External changes and deletions invalidate stale results.
Folder removal never deletes originals or separately selected nested folders.
Test nested selected roots, symlink escapes, Unicode paths, case collisions, path traversal, and Windows-invalid rename names on the portable validation layer.
Unsupported formats, unreadable files, missing models, and invalid model outputs are visible and recoverable.

## Interface

Search is accessible by the global shortcut and can be dismissed without terminating indexing.
Keyboard users can reach controls, move between results, preview, and open the selected result.
Filters, slash help, sort order, and empty/loading/error states behave consistently.
Preview and context-menu actions use backend-authorized ids.
Reduced motion and dark/light appearance remain usable.
Backpack cannot imply external dragging works until a real file drop has been verified.
Reference-based visual checks distinguish measured fidelity from inferred design.

## Later media slice

Use a short original video containing a known visual scene and spoken phrase, plus a short audio file.
Search must return the matching clip/audio item and seek to its verified timestamp.
Transcription quality and timestamp tolerance are measured against a known fixture transcript.

## Review and release

Space Bunny builds; Muse Spark 1.3 Free independently reviews actual source and test evidence.
High-severity correctness, privacy, or data-loss findings require fixes and re-review.
Record exact check commands and outcomes in docs/verification/.
Build and launch the macOS application and inspect its real UI.
Windows support remains architecturally required and runtime-unverified until a later test run.
Do not close the parity epic while required features or reference acceptance gates remain blocked.
