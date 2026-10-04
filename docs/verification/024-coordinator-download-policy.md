# Coordinator downloader checks

Date: 2026-10-04.

The coordinator ran the bounded inference and URL-policy checks using the completed worker's project-local build cache and temporary directory.
CARGO_BUILD_JOBS was 2 and no full model suite or model-cache rewrite was requested.

Command: `rtk proxy cargo test --manifest-path crates/inference/Cargo.toml --locked --lib --test unit --test preprocess --test url_policy -- --nocapture --test-threads=1`.
Result: exit zero, ten library tests, nine unit tests, twenty preprocessing tests, and twelve URL-policy tests passed.
The ordinary library run explicitly ignored its one live-download test.
The unsafe initial-URL and redirect tests ran in this bounded suite.

## Real production downloader

Before invoking the live test, the coordinator verified that its existing test-only tokenizer output was the expected 711649-byte pinned object and had no partial file.
This established the exact target before the test removed and regenerated that artifact.

Command: `rtk proxy cargo test --manifest-path crates/inference/Cargo.toml --locked --lib download::tests::live_downloads_and_verifies_one_pinned_tokenizer -- --ignored --exact --nocapture`.
Result: exit zero, one actual production downloader test passed.
The newly fetched tokenizer was 711649 bytes with SHA-256 91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854, matching its manifest pin.
The live test also asserts atomic completion without a remaining partial file.

These are coordinator-executed checks rather than inferred builder results.
They do not replace the required fresh Muse policy review, which remains rate-limited.
The local unsafe-hop fixtures do not establish behavior against a live hostile TLS server or live network-denied native application.

## Verification runner

The default backend gate now includes the native namespace regression target.
The coordinator first observed its new command-selection regression fail, then passed all three runner tests after the one-line target addition.
Expensive real-model suites remain explicit opt-in.
