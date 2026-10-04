# Coordinator backend and native transport checks

Date: 2026-10-04.

The coordinator reused the completed workers' build caches only after those workers stopped using them.
All test state used synthetic keys and project-local temporary directories.
No personal library or OS-keychain entry was accessed.

## Representative indexing first

Command: `rtk proxy cargo test --manifest-path src-tauri/Cargo.toml --locked --test backend_e2e indexes_a_generated_library_and_finds_content_by_body_text -- --exact --nocapture`.
Result: exit zero, one real production indexing/search test passed.

## Backend and namespace suites

Command: `rtk proxy cargo test --manifest-path src-tauri/Cargo.toml --locked --lib --test backend_e2e --test namespace`.
Result: exit zero, 158 library tests, thirteen integration tests, and six namespace tests passed.
The integration target includes actual Vision OCR retrieval, not only mocked helper output.

Environment: CARGO_TARGET_DIR was the absolute project-relative .local/backend/target path, CARGO_BUILD_JOBS was 2, and TMPDIR/TMP/TEMP used .local/backend/tmp.

## Representative settings transport first

Command: `rtk proxy cargo test --manifest-path scripts/verification/ipc-probe/Cargo.toml --locked --test transport captured_partial_settings_payload_is_accepted_and_preserves_omitted_fields -- --exact --nocapture`.
Result: exit zero, one captured-payload production-wrapper test passed.

Command: `rtk proxy cargo test --manifest-path scripts/verification/ipc-probe/Cargo.toml --locked --test transport`.
Result: exit zero, all fourteen production-wrapper transport tests passed.
Its isolated build cache and temporary directory were .local/frontend-ipc/target and .local/frontend-ipc/tmp.

## Boundaries and next investigation

These are coordinator-executed results, not estimates taken from builder reports.
The expensive real-model test was not repeated in this run.
MockRuntime transport tests do not render a window or establish a real OS-keychain round trip.
Muse backend review is still rate-limited and the desktop console still blocks native visual inspection.

Source inspection identified a Unicode snippet-offset hypothesis: matching in a lowercased copy can yield byte positions beyond the original text for expanding lowercase characters.
Space Bunny is now reproducing that case through real indexing/search before deciding whether to change production code.
The hypothesis is not reported as a confirmed runtime bug in this checkpoint.
