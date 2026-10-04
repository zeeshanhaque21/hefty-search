# Corpus revision and protocol dispatch assignments

Date: 2026-10-04.

The coordinator has assigned two disjoint correctness follow-ups after the completed media, rescan, and transport slices.
Space Bunny owns production media admission in lib.rs/media.rs and its protocol tests.
A separate Space Bunny backend owner owns state/model/commands/indexer and backend publication tests.
The frontend owner owns types, the polling hook, fixture adapter, and its UI regressions.
Build caches and temporary artifacts are separated; no lane may edit another lane's source.

## Bounded protocol dispatch

Admission must occur before thread creation, with at most four admitted workers and immediate bounded overload replies.
The real registered path must call the tested dispatcher rather than a parallel test-only implementation.
Tests must cover selected WAV equality, HEAD/ranges, busy admission, and permit release on success, panic, and spawn failure.
If the public Tauri test API cannot exercise OS protocol registration, that limit must remain explicit rather than passed by a source-string assertion.
Evidence belongs in .local/protocol-dispatch/.

## Corpus revision contract

AppState will gain an additive corpusRevision JSON integer reflecting successful in-process index publication.
It is a process-lifetime generation, not a persisted clock, a file mtime, a readiness flag, or a filesystem watcher.
Repeated state polls and settings-only updates must not publish new revisions.
SearchIndex replacement, rescan, removal, and rename publication must expose a changed revision even when indexing status remains completed or idle between frontend polls.

The frontend will accept an optional corpusRevision for legacy fixtures and retain status-transition fallback when the signal is missing or invalid.
It must refresh once for a changed valid revision, preserve current scope and query, invalidate stale responses, and never search an unknown or ambiguous folder scope.
The backend representative must perform a real selected-file mutation and actual background rescan before broader gates.
UI mocked publication tests prove polling behavior only and must not be reported as automatic filesystem detection or native indexing E2E.
Evidence belongs in .local/corpus-revision/backend/ and frontend/.

These follow-ups do not authorize watcher implementation, additional model profiling, personal-library indexing, native release, or relaxed independent review requirements.
The desktop remains locked and fresh Muse capacity remains rate-limited without a reset time or verdict.
