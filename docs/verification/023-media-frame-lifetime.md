# Media frame lifetime regression

Date: 2026-10-04.

Space Bunny reproduced default extract_video returning four frame paths that already failed to read with ENOENT.
The extraction scratch guard removed the files before the successful result reached its caller.
The repair attaches an owned directory lease to VideoExtraction, shared by clones through Arc and omitted from serialization.
Default frame files remain readable while any result clone is alive and are removed after the last clone drops.
Explicit caller-owned output directories are never leased or deleted by result cleanup.

Cleanup verifies an ownership marker for the exact engine-created directory before removal.
The builder added guards for absent or foreign markers, replaced directories, adoption of existing directories, distinct concurrent run directories, and durable output preservation.
No cleanup removes the shared scratch root or original source files.

## Coordinator proof

First command: `rtk proxy cargo test --manifest-path crates/media/Cargo.toml --locked --test real_fixture default_config_returns_frames_that_are_readable_after_the_call_returns -- --exact --nocapture --test-threads=1`.
Result: exit zero, one real default-configuration frame-lifetime test passed, four returned frames readable, no skip marker.
The coordinator visually inspected .local/media-extraction/tmp/repro-frame-2s.jpg and confirmed the blue planet with land and swirling clouds.

Full command: `rtk proxy cargo test --manifest-path crates/media/Cargo.toml --locked --lib --test real_fixture -- --test-threads=1 --nocapture`.
Result: exit zero, 79 unit tests and twelve real-fixture tests passed, with no skip markers.
The real-fixture suite finished in 82.87 seconds on this run; this is not a performance benchmark.

Documentation command: `rtk proxy cargo test --manifest-path crates/media/Cargo.toml --locked --doc`.
Result: exit zero, one documentation test passed.

The coordinator reused the completed media worker's project-local cache and temporary directory with CARGO_BUILD_JOBS=2.
Both original fixture SHA-256 values matched the fixture manifest after execution.
The builder also reports format and clippy with warnings denied passing.
Its persistent repair evidence is .local/media-extraction/lifetime-handoff.json.

## Accuracy boundaries

The published LFS identifier and linked ETag describe the same upstream object, not two independent trust sources.
The pinned ASR model digest is checked by the configured engine before use.
The raw word-error score was 0.5000 and the custom number-normalized score 0.2500 on one clip; remaining normalized errors are unexplained.
The scorer is a local heuristic, not a validated general ASR evaluation harness.
Word-specific seek accuracy and variable-frame-rate presentation timestamps remain unverified.

## Next integration

Space Bunny now owns the backend timestamped media indexing/search slice, using the repaired crate read-only.
It must retain temporary frame leases through actual embedding and persist sensitive timed outputs through the encrypted store.
Player seek integration, tool bundling, Windows execution, and required Muse acceptance remain open.
The fresh Muse media review failed with a rate-limit error and supplied no verdict or reset time.
