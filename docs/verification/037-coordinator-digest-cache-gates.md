# Coordinator digest and cache gate checks

Date: 2026-10-04.

The model-dependent profile test is now explicitly ignored by ordinary gates and still fails loudly when selected without its required cache.
The coordinator first ran the real pinned-tokenizer digest case through the production hashing implementation.
Command: `rtk proxy cargo test --manifest-path crates/inference/Cargo.toml --locked --lib hash::tests::hardware_digest_of_the_real_pinned_tokenizer_matches_its_public_pin -- --ignored --exact --nocapture`.
Result: exit zero, one test passed with actual cached input, and twenty cases were filtered out.
This exercises the 711649-byte tokenizer against its unchanged public digest, not a simulated model or a whole-engine load.

## Ordinary gate with selected empty profile root

The selected .local/inference-abi/empty-models directory contained zero entries.
HEFTY_LOAD_PROFILE_ROOT pointed there while the coordinator ran the ordinary lib, unit, preprocess, and url_policy targets with locked dependencies and one test thread.
Result: exit zero, fifteen library tests with six explicit ignores, twenty unit tests, nine preprocessing tests, and twelve URL-policy tests passed.
Total: 56 passing tests, six explicit ignored cases, and no runtime skip markers.
The model-dependent profile case moved from the passing set to the opt-in set; no test was deleted or replaced by an early return.
The public models directory remained present and read-only, so this is selected-root and inspected unit-path proof rather than a claim that the entire machine had no model cache.

## Same test, opposite roots

The coordinator explicitly selected profile_tests::profile_one_pinned_tokenizer_through_the_production_verify_seam with --ignored --exact.
Against the selected empty profile root, it returned the expected exit 101, zero passing tests, one failed test, and a ModelsMissing error.
That is the intended negative control, not a broken ordinary development gate.
Against the real models root, it returned exit zero and one passing test.
The production verify_spec_files seam verified the whole text spec: two files totaling 436650786 bytes, including the 711649-byte tokenizer.
The observed verification time was 191.544 milliseconds on this run, not a new full-cache load benchmark or an explanation of the earlier backend delay.

The coordinator also passed inference cargo fmt --check and cargo clippy --all-targets --locked with warnings denied.
All commands reused the paused inference worker's project-local cache, two Cargo build jobs, and project-local temporary directories.
No engine session was loaded, no full real-model suite ran, and no model download or cache mutation occurred.

## Acceptance boundary

The coordinator verifies the SDK layout preflight, actual pinned input, multi-chunk/tamper unit gates, and explicit cache-selection behavior.
A fresh required Muse review of the digest FFI, session ses_ef89579d7ffeTpWr0aK7Dfok6p, returned Rate limit exceeded. Please try again later.
It produced no verdict or reset time, and no substitute reviewer was used.
Compiled layout and digest checks do not by themselves constitute an independent unsafe-code safety review.
Earlier backend timing, native UI rendering, Windows runtime, media source delivery, and whole-app acceptance remain open.
