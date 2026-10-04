# Download-policy hardening remains open

Date: 2026-10-04.

The independent inference-core PASS applies to the reviewed baseline, not an automatic acceptance of later hardening edits.
The first hardening handoff introduced URL/redirect validation and corrected the preprocessing comment, but its last reported checks failed.
The builder reported six passing and one failing library tests, and seven passing and five failing URL-policy tests.
Later edits were not rechecked, so their current behavior is unverified.
No production-client small download or live redirect-blocking proof ran in that handoff.

A fresh Space Bunny worker now owns the inference hardening paths.
It must clear the bounded tests and clippy/format checks, verify one small pinned tokenizer through the actual downloader, and document the redirect-contact proof boundary.
It must not repeat the expensive full-model suite or mutate the real model cache.
Guessed CDN region labels require removal or source-backed justification.
Regular Cargo dependencies are already available to integration tests; the earlier suggestion that serde_json needed duplication in dev-dependencies is not a confirmed compiler blocker.

The backend's real-model fusion and native app acceptance remain separate gates.
